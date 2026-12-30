use super::*;
use std::net::TcpListener;

fn context() -> (Context, mpsc::Receiver<Delivery>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let socket = TcpStream::connect(address).unwrap();
    let (_, peer) = listener.accept().unwrap();
    let mut shared = Shared {
        enabled: true,
        ..Shared::default()
    };
    shared.settings.web_access = true;
    shared.settings.tv_remote = true;
    shared.catalog.tv_remote = crate::tv_remote::Status::Ready;
    shared.devices.push(Device {
        verified: true,
        id: "phone".into(),
        name: "Phone".into(),
        hash: "".into(),
        paired: unix_now(),
        last_seen: unix_now(),
        last_ip: None,
    });
    shared.connections.insert(
        peer,
        Connection {
            stream: socket,
            device: Some("phone".into()),
        },
    );
    let (sender, receiver) = mpsc::sync_channel(8);
    (
        Context {
            shared: Arc::new(Mutex::new(shared)),
            path: PathBuf::new(),
            sender,
            weather: Arc::new(crate::weather_service::Client::new(None).unwrap()),
            language: Arc::new(AtomicUsize::new(0)),
            address,
            capture: Arc::new(Mutex::new(())),
            peer,
            epoch: 0,
        },
        receiver,
    )
}

fn answer(receiver: &mpsc::Receiver<Delivery>, value: Result<Preview, String>) {
    let delivery = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
    let Event::Preview { reply, .. } = delivery.event else {
        panic!("expected preview")
    };
    reply.send(value).unwrap();
}

fn luma() -> Preview {
    Preview::Luma(Frame {
        key: 42,
        on_screen: true,
        image: Some(image::RgbaImage::from_pixel(
            4,
            4,
            image::Rgba([1, 2, 3, 255]),
        )),
    })
}

#[test]
fn display_preview_captures_off_sdl_and_reuses_the_shared_rate_limited_jpeg() {
    let (context, receiver) = context();
    thread::scope(|scope| {
        scope.spawn(move || {
            answer(&receiver, Ok(Preview::Display));
            answer(&receiver, Ok(Preview::Display));
            answer(&receiver, Ok(Preview::Display));
        });
        let picture = picture_with(&context, || Ok(b"captured jpeg".to_vec())).unwrap();
        assert!(picture.source == Source::Display);
        assert!(
            !picture.on_screen,
            "display pixels must not enable Luma taps"
        );
        assert_eq!(&**picture.jpeg, b"captured jpeg");
        let cached = picture_with(&context, || panic!("fresh cache must be shared")).unwrap();
        assert!(Arc::ptr_eq(&picture.jpeg, &cached.jpeg));
        context
            .shared
            .lock()
            .unwrap()
            .preview
            .as_mut()
            .unwrap()
            .checked = Instant::now() - PREVIEW_CHECK * 2;
        let cached = picture_with(&context, || panic!("display capture is rate limited")).unwrap();
        assert!(Arc::ptr_eq(&picture.jpeg, &cached.jpeg));
    });
}

#[test]
fn switcher_preview_requires_full_control_even_when_cached() {
    let (context, receiver) = context();
    let overlay = || {
        Preview::Switcher(Frame {
            key: 7,
            on_screen: true,
            image: Some(image::RgbaImage::new(4, 4)),
        })
    };
    thread::scope(|scope| {
        scope.spawn(move || {
            answer(&receiver, Ok(overlay()));
            answer(&receiver, Ok(overlay()));
        });
        let picture = picture_with(&context, || panic!("foreground overlay uses SDL")).unwrap();
        assert!(picture.on_screen && picture.source == Source::Switcher);
        context.shared.lock().unwrap().settings.tv_remote = false;
        // Neither a fresh cache hit nor a late SDL response may expose the overlay.
        assert!(picture_with(&context, || panic!("no display capture")).is_err());
        assert!(context.shared.lock().unwrap().preview.is_none());
    });
}

#[test]
fn returning_to_luma_during_capture_discards_the_display_pixels() {
    let (context, receiver) = context();
    thread::scope(|scope| {
        scope.spawn(move || {
            answer(&receiver, Ok(Preview::Display));
            answer(&receiver, Ok(luma()));
        });
        let picture = picture_with(&context, || Ok(b"discarded pixels".to_vec())).unwrap();
        assert!(picture.source == Source::Luma);
        assert!(picture.on_screen);
        assert_eq!(picture.key, 42);
    });
}

#[test]
fn a_private_page_during_capture_discards_pixels_and_reports_failure() {
    let (context, receiver) = context();
    thread::scope(|scope| {
        scope.spawn(move || {
            answer(&receiver, Ok(Preview::Display));
            answer(&receiver, Err("Private TV screen".into()));
        });
        let error = picture_with(&context, || Ok(b"private pixels".to_vec()))
            .err()
            .unwrap();
        assert_eq!(error, "Private TV screen");
        assert!(context.shared.lock().unwrap().preview.is_none());
    });
}

#[test]
fn disabling_full_control_or_revoking_the_device_during_capture_discards_pixels() {
    for revoke in [false, true] {
        let (context, receiver) = context();
        thread::scope(|scope| {
            scope.spawn(move || {
                answer(&receiver, Ok(Preview::Display));
                answer(&receiver, Ok(Preview::Display));
            });
            let result = picture_with(&context, || {
                let mut shared = context.shared.lock().unwrap();
                if revoke {
                    shared.devices.clear();
                } else {
                    shared.settings.tv_remote = false;
                }
                Ok(b"discarded pixels".to_vec())
            });
            assert!(result.is_err());
            assert!(context.shared.lock().unwrap().preview.is_none());
        });
    }
}

#[test]
fn capture_errors_are_not_replaced_by_a_home_picture() {
    let (context, receiver) = context();
    thread::scope(|scope| {
        scope.spawn(move || {
            answer(&receiver, Ok(Preview::Display));
            answer(&receiver, Ok(Preview::Display));
        });
        let result = picture_with(&context, || Err("capture service unavailable".into()));
        assert_eq!(result.err().unwrap(), "capture service unavailable");
        assert!(context.shared.lock().unwrap().preview.is_none());
        let retry = picture_with(&context, || panic!("failures are rate limited too"));
        assert_eq!(retry.err().unwrap(), "capture service unavailable");
    });
}

#[test]
fn a_display_request_without_full_control_never_calls_capture() {
    let (context, receiver) = context();
    context.shared.lock().unwrap().settings.tv_remote = false;
    thread::scope(|scope| {
        scope.spawn(move || answer(&receiver, Ok(Preview::Display)));
        assert!(picture_with(&context, || panic!("not authorized")).is_err());
    });
}
