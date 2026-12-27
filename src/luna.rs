//! Bounded LS2 calls on each worker thread's reused GLib context and handle.
//! The hub sees the installed native executable. LSCallFromApplication (the
//! luna-send-pub -a path) instead requires an impersonation privilege we lack.
//! `subscribe_as_app` is the one exception: as root, it holds a subscription
//! through the system bus `luna-send -a`, which may act for an app ID.
use crate::app_subscription::{self, AppSubscription};
use libc::{c_char, c_int, c_ulong, c_void};
use serde_json::Value;
use std::{
    cell::RefCell,
    ffi::{CStr, CString},
    io::{self, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    process::Command,
    ptr,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const MAX_REPLY: usize = 2 * 1024 * 1024;

// Layout from the NDK's public luna-service2/lunaservice.h.
#[repr(C)]
struct Error {
    code: c_int,
    message: *mut c_char,
    file: *const c_char,
    line: c_int,
    function: *const c_char,
    padding: *mut c_void,
    magic: c_ulong,
}

#[link(name = "luna-service2")]
unsafe extern "C" {
    fn LSErrorInit(error: *mut Error) -> bool;
    fn LSErrorFree(error: *mut Error);
    fn LSRegister(name: *const c_char, handle: *mut *mut c_void, error: *mut Error) -> bool;
    fn LSUnregister(handle: *mut c_void, error: *mut Error) -> bool;
    fn LSGmainContextAttach(handle: *mut c_void, context: *mut c_void, error: *mut Error) -> bool;
    fn LSCallOneReply(
        handle: *mut c_void,
        uri: *const c_char,
        payload: *const c_char,
        callback: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> bool,
        userdata: *mut c_void,
        token: *mut c_ulong,
        error: *mut Error,
    ) -> bool;
    fn LSCall(
        handle: *mut c_void,
        uri: *const c_char,
        payload: *const c_char,
        callback: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> bool,
        userdata: *mut c_void,
        token: *mut c_ulong,
        error: *mut Error,
    ) -> bool;
    fn LSCallCancel(handle: *mut c_void, token: c_ulong, error: *mut Error) -> bool;
    fn LSMessageGetPayload(message: *mut c_void) -> *const c_char;
    fn LSMessageGetResponseToken(message: *mut c_void) -> c_ulong;
    fn LSMessageIsHubErrorMessage(message: *mut c_void) -> bool;
    fn LSMessageGetMethod(message: *mut c_void) -> *const c_char;
}

#[link(name = "glib-2.0")]
unsafe extern "C" {
    fn g_main_context_new() -> *mut c_void;
    fn g_main_context_iteration(context: *mut c_void, may_block: c_int) -> c_int;
    fn g_main_context_unref(context: *mut c_void);
}

impl Error {
    fn new() -> Self {
        // SAFETY: the public error structure is zero-initializable; LS2 then
        // initializes its cookie before any other error API uses it.
        unsafe {
            let mut error = std::mem::zeroed();
            LSErrorInit(&mut error);
            error
        }
    }

    fn describe(&self, stage: &str) -> String {
        let detail = if self.message.is_null() {
            String::new()
        } else {
            // SAFETY: LS2 owns this NUL-terminated string until LSErrorFree.
            unsafe { CStr::from_ptr(self.message) }
                .to_string_lossy()
                .chars()
                .take(240)
                .collect()
        };
        format!("LS2 {stage} failed ({}): {detail}", self.code)
    }
}

impl Drop for Error {
    fn drop(&mut self) {
        // SAFETY: every Error was initialized and is freed exactly once.
        unsafe { LSErrorFree(self) };
    }
}

#[derive(Default)]
struct Reply {
    token: c_ulong,
    result: Option<Result<(Value, bool), String>>,
}

/// Ordinary service replies (including application-level `returnValue: false`) and deterministic
/// hub refusals leave the client's hub connection healthy. Discard the connection only on hub
/// transport/service-down errors or request/timeout failures so normal fallback paths do not
/// recreate per-call connections.
fn reusable_reply(hub_error: bool, method: Option<&str>) -> bool {
    if !hub_error {
        return true;
    }
    matches!(
        method,
        Some(
            "UnknownMethod"
                | "PermissionDenied"
                | "ServiceNotExist"
                | "BadMessage"
                | "UnAuthorised"
        )
    )
}

extern "C" fn receive(_handle: *mut c_void, message: *mut c_void, userdata: *mut c_void) -> bool {
    if message.is_null() || userdata.is_null() {
        return true;
    }
    // SAFETY: LS2 invokes this only while this connection's context is iterated
    // on the worker. `userdata` is the raw pointer owned by `Connection` and
    // stays valid until `Drop` reclaims it after `LSUnregister` succeeds.
    unsafe {
        let reply = userdata.cast::<Reply>();
        // The connection is reused, so a late reply to an earlier call must not answer this one.
        let expected = ptr::addr_of!((*reply).token).read();
        if expected == 0 || LSMessageGetResponseToken(message) != expected {
            return true;
        }
        let hub_error = LSMessageIsHubErrorMessage(message);
        let method = if hub_error {
            let method = LSMessageGetMethod(message);
            if method.is_null() {
                None
            } else {
                Some(CStr::from_ptr(method).to_string_lossy())
            }
        } else {
            None
        };
        let reusable = reusable_reply(hub_error, method.as_deref());
        let payload = LSMessageGetPayload(message);
        let outcome = if payload.is_null() {
            Err("Luna reply has no payload".into())
        } else {
            let size = libc::strnlen(payload, MAX_REPLY + 1);
            if size > MAX_REPLY {
                Err("TV response is too large".into())
            } else {
                let bytes = std::slice::from_raw_parts(payload.cast::<u8>(), size);
                serde_json::from_slice(bytes)
                    .map(|value| (value, reusable))
                    .map_err(|error| format!("Invalid Luna JSON: {error}"))
            }
        };
        let _ = ptr::replace(ptr::addr_of_mut!((*reply).result), Some(outcome));
    }
    true
}

struct Connection {
    handle: *mut c_void,
    context: *mut c_void,
    reply: *mut Reply,
}

impl Connection {
    fn open() -> Result<Self, String> {
        Self::open_named(None)
    }

    /// `name`: a service name the executable's LS2 role allows (sam identifies a registerApp
    /// caller by it); None registers anonymously.
    fn open_named(name: Option<&CStr>) -> Result<Self, String> {
        let mut error = Error::new();
        let mut connection = Self {
            handle: ptr::null_mut(),
            // SAFETY: GLib returns a new context owned by this connection.
            context: unsafe { g_main_context_new() },
            reply: Box::into_raw(Box::default()),
        };
        if connection.context.is_null() {
            return Err("Could not allocate a Luna event context".into());
        }
        // Anonymous registration still authenticates the executable and its LS2
        // role, and avoids colliding with SDL's own app-named registration.
        // SAFETY: output/error pointers are valid; no fake application ID is sent.
        let name = name.map_or(ptr::null(), CStr::as_ptr);
        if !unsafe { LSRegister(name, &mut connection.handle, &mut error) } {
            return Err(error.describe("registration"));
        }
        // SAFETY: the registered handle and private context stay alive together.
        if !unsafe { LSGmainContextAttach(connection.handle, connection.context, &mut error) } {
            return Err(error.describe("context attachment"));
        }
        Ok(connection)
    }

    fn request(
        &mut self,
        uri: &str,
        payload: &Value,
        timeout: Duration,
    ) -> Result<(Value, bool), String> {
        let uri = CString::new(uri).map_err(|_| "Invalid Luna URI")?;
        let payload = CString::new(payload.to_string()).map_err(|_| "Invalid Luna payload")?;
        let mut error = Error::new();
        // SAFETY: only this thread accesses `self.reply`, and no LS2 callback runs
        // until `g_main_context_iteration` below. Using raw pointers throughout
        // preserves `userdata`'s provenance instead of aliasing through a `Box`.
        unsafe {
            ptr::addr_of_mut!((*self.reply).token).write(0);
            let _ = ptr::replace(ptr::addr_of_mut!((*self.reply).result), None);
        }
        let userdata = self.reply.cast::<c_void>();
        let mut token = 0;
        // SAFETY: the strings outlive this request, and the reply slot outlives the handle.
        if !unsafe {
            LSCallOneReply(
                self.handle,
                uri.as_ptr(),
                payload.as_ptr(),
                receive,
                userdata,
                &mut token,
                &mut error,
            )
        } {
            return Err(error.describe("call submission"));
        }
        // Replies arrive only while this thread iterates the context below.
        // SAFETY: same single-threaded raw-pointer access as above.
        unsafe { ptr::addr_of_mut!((*self.reply).token).write(token) };
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            // SAFETY: only this worker drives this private context. Iteration is
            // nonblocking, so a missing service cannot hold the UI or this loop.
            unsafe { g_main_context_iteration(self.context, 0) };
            // SAFETY: `g_main_context_iteration` has returned, so no callback is active.
            if let Some(result) =
                unsafe { ptr::replace(ptr::addr_of_mut!((*self.reply).result), None) }
            {
                return result;
            }
            thread::sleep(Duration::from_millis(2));
        }
        let mut cancel_error = Error::new();
        // SAFETY: handle/token belong to this live request. Even a refused cancel
        // leaves its callback allocation alive until unregistering on drop.
        if !unsafe { LSCallCancel(self.handle, token, &mut cancel_error) } {
            let _ = writeln!(
                io::stderr(),
                "{}",
                cancel_error.describe("timeout cancellation")
            );
        }
        Err("The TV service timed out".into())
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            let mut error = Error::new();
            // SAFETY: unregister before freeing the context or callback storage.
            if !unsafe { LSUnregister(self.handle, &mut error) } {
                // A refused unregister can retain the callback. Preserve its
                // context and heap slot before logging so a stderr error cannot
                // free them or abort thread-local teardown.
                self.handle = ptr::null_mut();
                self.context = ptr::null_mut();
                self.reply = ptr::null_mut();
                let _ = writeln!(io::stderr(), "{}", error.describe("unregistration"));
                return;
            }
            self.handle = ptr::null_mut();
        }
        if !self.context.is_null() {
            // SAFETY: no live LS2 connection can now dispatch on this context.
            unsafe { g_main_context_unref(self.context) };
            self.context = ptr::null_mut();
        }
        if !self.reply.is_null() {
            // SAFETY: allocated with `Box::into_raw` in `open_named`; no live
            // LS2 handle can dispatch to it after `LSUnregister` succeeds.
            unsafe { drop(Box::from_raw(self.reply)) };
            self.reply = ptr::null_mut();
        }
    }
}

pub fn call(uri: &str, payload: &Value) -> Result<Value, String> {
    call_with_timeout(uri, payload, Duration::from_millis(6500))
}

thread_local! {
    static IDLE: RefCell<Option<Connection>> = const { RefCell::new(None) };
}

/// Reuses this thread's connection. LG's Node service library holds a caller's socket until its
/// garbage collector runs, so a connection per call grows Homebrew Channel's descriptors without
/// a practical bound. Transport, timeout and hub service-down failures discard the connection so
/// the next call opens a fresh one without replaying the failed call.
pub fn call_with_timeout(uri: &str, payload: &Value, timeout: Duration) -> Result<Value, String> {
    let mut connection = match IDLE.take() {
        Some(connection) => connection,
        None => Connection::open()?,
    };
    let (response, reusable) = connection.request(uri, payload, timeout)?;
    if reusable {
        IDLE.set(Some(connection));
    }
    Ok(response)
}

type Sink = Box<dyn FnMut(Value) + Send>;

extern "C" fn deliver(_handle: *mut c_void, message: *mut c_void, userdata: *mut c_void) -> bool {
    if message.is_null() || userdata.is_null() {
        return true;
    }
    // SAFETY: userdata is the leaked sink of a subscription whose connection lives for the
    // rest of the process, and LS2 calls this only on that subscription's worker thread.
    unsafe {
        let payload = LSMessageGetPayload(message);
        if payload.is_null() {
            return true;
        }
        let size = libc::strnlen(payload, MAX_REPLY + 1);
        if size > MAX_REPLY {
            return true;
        }
        let bytes = std::slice::from_raw_parts(payload.cast::<u8>(), size);
        if let Ok(value) = serde_json::from_slice(bytes) {
            let sink = &mut *userdata.cast::<Sink>();
            // A panic must not unwind into LS2's C frames, which would abort the process.
            if catch_unwind(AssertUnwindSafe(|| sink(value))).is_err() {
                eprintln!("Luna subscription: handler panicked");
            }
        }
    }
    true
}

/// A subscription kept for the life of the process on its own thread and LS2 connection,
/// e.g. sam's registerApp lifecycle events. Each reply goes to `on_message` on that thread.
/// Returns once the service has answered the call: an error if the connection or call fails,
/// the first reply has `returnValue: false`, or no reply comes within `timeout`.
pub fn subscribe(
    name: Option<&str>,
    uri: &str,
    payload: &Value,
    timeout: Duration,
    mut on_message: impl FnMut(Value) + Send + 'static,
) -> Result<(), String> {
    let name = name
        .map(CString::new)
        .transpose()
        .map_err(|_| "Invalid Luna service name")?;
    let uri = CString::new(uri).map_err(|_| "Invalid Luna URI")?;
    let payload = CString::new(payload.to_string()).map_err(|_| "Invalid Luna payload")?;
    let (started, handshake) = mpsc::sync_channel::<Result<(), String>>(1);
    let mut first = Some(started.clone());
    let sink: Sink = Box::new(move |value: Value| {
        if let Some(started) = first.take() {
            let result = if value.get("returnValue").and_then(Value::as_bool) == Some(false) {
                Err(format!("Luna subscription refused: {value}"))
            } else {
                Ok(())
            };
            let _ = started.send(result);
        }
        on_message(value);
    });
    thread::Builder::new()
        .name("luna-subscription".into())
        .spawn(move || {
            let connection = match Connection::open_named(name.as_deref()) {
                Ok(connection) => connection,
                Err(error) => {
                    return drop(started.send(Err(format!("Luna subscription: {error}"))));
                }
            };
            let userdata = Box::into_raw(Box::new(sink));
            let mut error = Error::new();
            let mut token = 0;
            // SAFETY: strings outlive the call; once submitted, the sink is never freed.
            if !unsafe {
                LSCall(
                    connection.handle,
                    uri.as_ptr(),
                    payload.as_ptr(),
                    deliver,
                    userdata.cast(),
                    &mut token,
                    &mut error,
                )
            } {
                // SAFETY: a refused call never registered the callback, so nothing else holds it.
                drop(unsafe { Box::from_raw(userdata) });
                let message = format!("Luna subscription: {}", error.describe("call submission"));
                return drop(started.send(Err(message)));
            }
            drop(started);
            loop {
                // SAFETY: this thread alone drives the connection's private context.
                unsafe { g_main_context_iteration(connection.context, 1) };
            }
        })
        .map_err(|error| error.to_string())?;
    match handshake.recv_timeout(timeout) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err("Luna subscription: no reply".into()),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err("Luna subscription ended".into()),
    }
}

/// Like `subscribe`, but the call is made as `app_id` by a root `luna-send -a` child, which the
/// system bus lets act for an app. For a Home manifest staged under LG's app-ID based role
/// (webOS 10/11), where Luma's own connection cannot be that app. Requires root. Does not wait
/// for the service; see `app_subscription::subscribe` for how replies and failures are reported.
pub fn subscribe_as_app(
    app_id: &str,
    uri: &str,
    payload: &Value,
    timeout: Duration,
    on_message: impl FnMut(Value) + Send + 'static,
    on_end: impl FnOnce(bool) + Send + 'static,
) -> Result<AppSubscription, String> {
    let mut command = Command::new("/usr/bin/luna-send");
    command.args(["-a", app_id, "-i", uri, &payload.to_string()]);
    app_subscription::subscribe(
        command,
        timeout,
        on_message,
        on_end,
        app_subscription::spawn_thread,
    )
}
