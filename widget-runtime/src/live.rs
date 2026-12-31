//! A connection that stays open while its card is on screen: a WebSocket on the approved
//! server, or an MQTT broker. The script describes it. Only the host talks to it.
mod mqtt;
mod stream;
mod websocket;
use super::{
    Access, Connection, Failure, Request,
    connection::{Purpose, Values, json, named, names, only, path, scalar},
    feed, invalid,
    login::{at, same},
};
use mlua::{Result, Table, Value as LuaValue};
use serde_json::Value;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use stream::Stream;
pub use websocket::{base64, frame};

/// The most one message, and all of `ctx.live`, may hold.
pub(super) const MESSAGE: usize = 64 * 1024;
const TOPICS: usize = 16;
const STEPS: usize = 8;
const BODY: usize = 8 * 1024;
/// Waiting messages. Beyond that, the server has to wait instead.
const WAITING: usize = 64;
const WAITING_BYTES: usize = 256 * 1024;
/// How long a server may take from the first byte until everything is subscribed.
const GREETING: Duration = Duration::from_secs(10);
const PING: Duration = Duration::from_secs(30);
const SILENCE: Duration = Duration::from_secs(75);
const RECEIPT: Duration = Duration::from_secs(5);

/// Something to send: any text for a WebSocket, or a topic's payload for MQTT.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    topic: Option<String>,
    body: Value,
}

impl Message {
    pub(super) fn parse(entry: &Table, mqtt: bool, known: &[&str]) -> Result<Self> {
        let topic = entry.raw_get::<Option<String>>("topic")?;
        if topic.is_some() != mqtt || !topic.iter().all(|topic| mqtt::valid_topic(topic, false)) {
            return Err(invalid(if mqtt {
                "A message needs a topic without wildcards"
            } else {
                "Only an MQTT message has a topic"
            }));
        }
        let body = json(entry.raw_get::<LuaValue>("message")?, 6, &mut 256)?;
        if body.to_string().len() > BODY {
            return Err(invalid("A message allows at most 8 KiB"));
        }
        if !names(&body, known, false) {
            return Err(invalid("Unknown placeholder in a message"));
        }
        Ok(Self { topic, body })
    }

    // Text is sent as it is, anything else as JSON.
    fn text(&self, values: &Values) -> String {
        match super::connection::fill(&self.body, values) {
            Some(Value::String(text)) => text,
            Some(value) => value.to_string(),
            None => String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Step {
    /// Wait for a message with these fields first, such as the server's greeting.
    after: Values,
    message: Message,
}

/// What a script wants to follow.
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    /// The server sends a new snapshot on each WebSocket connection.
    pub reset: bool,
    /// Where to open the WebSocket. MQTT has topics instead.
    request: Option<Request>,
    topics: BTreeMap<String, String>,
    send: Vec<Step>,
}

impl Live {
    pub(super) fn parse(connection: &Connection, table: &Table, known: &[&str]) -> Result<Self> {
        let mqtt = connection.mqtt();
        let mut topics = BTreeMap::new();
        let request = if mqtt {
            only(table, &["topics", "send"])?;
            table
                .raw_get::<Table>("topics")?
                .for_each::<String, String>(|name, topic| {
                    named(&name)?;
                    if !mqtt::valid_topic(&topic, true) {
                        return Err(invalid("Invalid MQTT topic"));
                    }
                    topics.insert(name, topic);
                    if topics.len() > TOPICS {
                        return Err(invalid("Follow at most 16 topics"));
                    }
                    Ok(())
                })?;
            if topics.is_empty() {
                return Err(invalid("Follow at least one topic"));
            }
            None
        } else {
            only(table, &["path", "query", "send", "reset"])?;
            Some(Request::parse(table, Purpose::Load, known)?)
        };
        let list = table.raw_get::<Option<Table>>("send")?;
        let count = list.as_ref().map_or(0, Table::raw_len);
        if count > STEPS {
            return Err(invalid("Send at most 8 messages after connecting"));
        }
        // Only these messages may carry the token, for services that ask for it this way.
        let known: Vec<_> = known.iter().copied().chain(["token"]).collect();
        let known = if mqtt { &[] } else { known.as_slice() };
        let mut send = Vec::with_capacity(count);
        for entry in list.iter().flat_map(|list| list.sequence_values::<Table>()) {
            let entry = entry?;
            only(&entry, &["after", "topic", "message"])?;
            let mut after = Values::new();
            if let Some(fields) = entry.raw_get::<Option<Table>>("after")? {
                fields.for_each::<String, LuaValue>(|key, value| {
                    if mqtt || !path(&key) || after.len() == 4 {
                        return Err(invalid("after names up to 4 fields of a WebSocket message"));
                    }
                    after.insert(key, scalar(value)?);
                    Ok(())
                })?;
            }
            let message = Message::parse(&entry, mqtt, known)?;
            send.push(Step { after, message });
        }
        Ok(Self {
            reset: match table.raw_get::<LuaValue>("reset")? {
                LuaValue::Nil => false,
                LuaValue::Boolean(value) => value,
                _ => return Err(invalid("reset must be true or false")),
            },
            request,
            topics,
            send,
        })
    }
}

#[derive(Debug, PartialEq)]
enum Event {
    /// Connected, and subscribed if the protocol does that itself.
    Open,
    Messages(Vec<Value>),
    Answer(Vec<u8>),
    /// The server has the message with this ID.
    Received(u16),
}

trait Codec {
    fn hello(&self) -> Vec<u8>;
    /// Take one event off the start of the buffer. `None` until more has arrived.
    fn decode(&mut self, buffer: &mut Vec<u8>) -> std::result::Result<Option<Event>, Failure>;
    /// With an ID if the server confirms it.
    fn encode(&mut self, topic: Option<&str>, text: &str) -> (Vec<u8>, Option<u16>);
    fn ping(&self) -> Vec<u8>;
    fn bye(&self) -> Vec<u8>;
}

struct Outgoing {
    topic: Option<String>,
    text: String,
    sent: mpsc::SyncSender<bool>,
}

/// Sends the message of an activated row over the open connection.
#[derive(Clone)]
pub struct Sender {
    outgoing: mpsc::Sender<Outgoing>,
    values: Arc<Values>,
}

impl Sender {
    /// Whether it was sent, and with MQTT, whether the broker confirmed it.
    pub fn send(&self, message: &Message) -> bool {
        let (sent, result) = mpsc::sync_channel(1);
        let outgoing = Outgoing {
            topic: message.topic.clone(),
            text: message.text(&self.values),
            sent,
        };
        self.outgoing.send(outgoing).is_ok() && result.recv_timeout(RECEIPT).unwrap_or(false)
    }
}

#[derive(Default)]
struct Inbox {
    messages: VecDeque<Value>,
    bytes: usize,
    ready: bool,
    ended: Option<Failure>,
}

#[derive(Default)]
struct Shared {
    inbox: Mutex<Inbox>,
    fresh: AtomicBool,
    stop: AtomicBool,
}

impl Shared {
    fn inbox(&self) -> MutexGuard<'_, Inbox> {
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn full(&self) -> bool {
        let inbox = self.inbox();
        inbox.messages.len() >= WAITING || inbox.bytes >= WAITING_BYTES
    }

    fn change(&self, change: impl FnOnce(&mut Inbox)) {
        change(&mut self.inbox());
        self.fresh.store(true, Ordering::Release);
    }
}

/// One session on its own thread. Dropping it closes the connection.
pub struct Link {
    live: Live,
    shared: Arc<Shared>,
    sender: Sender,
    pub begun: Instant,
}

impl Link {
    pub fn open(access: &Access, live: &Live) -> Self {
        let shared = Arc::<Shared>::default();
        let (outgoing, receiver) = mpsc::channel();
        let session = Session::new(access, live);
        let inbox = shared.clone();
        let started = std::thread::Builder::new()
            .name("luma-live".into())
            .spawn(move || {
                let end = session
                    .and_then(|(mut session, server, lan)| {
                        let mut stream = Stream::connect(&server, lan)?;
                        session.run(&mut stream, &inbox, &receiver)
                    })
                    .err();
                inbox.change(|inbox| {
                    inbox.ready = false;
                    inbox.ended = Some(end.unwrap_or(Failure::Offline));
                });
            });
        if started.is_err() {
            shared.change(|inbox| inbox.ended = Some(Failure::Offline));
        }
        Self {
            live: live.clone(),
            shared,
            sender: Sender {
                outgoing,
                values: Arc::new(access.values.clone()),
            },
            begun: Instant::now(),
        }
    }

    pub fn follows(&self, live: &Live) -> bool {
        self.live == *live
    }

    /// Whether something happened since the last `take`. Cheap enough for every frame.
    pub fn fresh(&self) -> bool {
        self.shared.fresh.load(Ordering::Acquire)
    }

    pub fn ready(&self) -> bool {
        self.shared.inbox().ready
    }

    /// New messages in order, and why the connection ended if it did.
    pub fn take(&self) -> (Vec<Value>, Option<Failure>) {
        self.shared.fresh.store(false, Ordering::Release);
        let mut inbox = self.shared.inbox();
        inbox.bytes = 0;
        (inbox.messages.drain(..).collect(), inbox.ended.clone())
    }

    pub fn sender(&self) -> Sender {
        self.sender.clone()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
    }
}

/// Everything the thread needs. No Debug, so no token in logs.
struct Session {
    codec: Box<dyn Codec + Send>,
    connection: Connection,
    // Never empty: MQTT has no token to look for.
    token: Option<String>,
    steps: VecDeque<(Values, Option<String>, String)>,
}

impl Session {
    fn new(
        access: &Access,
        live: &Live,
    ) -> std::result::Result<(Self, ureq::http::Uri, bool), Failure> {
        let connection = access.connection;
        let wrong = || Failure::from("Invalid connection");
        if !connection.accepts(access.server) {
            return Err(wrong());
        }
        let mut values = access.values.clone();
        let (codec, url): (Box<dyn Codec + Send>, _) = if let Some(request) = &live.request {
            if !feed::valid_token(access.token) {
                return Err(wrong());
            }
            values.insert("token".into(), access.token.into());
            let url = request
                .url(access.server, connection.lan(), access.values)
                .and_then(|url| url.parse().ok())
                .ok_or_else(wrong)?;
            let socket = websocket::WebSocket::new(&url, connection.scheme(), access.token);
            (Box::new(socket), url)
        } else {
            let username = access.username.unwrap_or_default();
            let client = mqtt::Mqtt::new(username, access.token, live.topics.clone());
            (
                Box::new(client),
                access.server.parse().map_err(|_| wrong())?,
            )
        };
        let steps = live
            .send
            .iter()
            .map(|step| {
                let message = &step.message;
                (
                    step.after.clone(),
                    message.topic.clone(),
                    message.text(&values),
                )
            })
            .collect();
        let session = Self {
            codec,
            connection: connection.clone(),
            token: (!connection.mqtt()).then(|| access.token.to_owned()),
            steps,
        };
        Ok((session, url, connection.lan()))
    }

    /// Returns only when the connection ends. `Ok` if Luma closed it.
    fn run(
        &mut self,
        stream: &mut Stream,
        shared: &Shared,
        outgoing: &mpsc::Receiver<Outgoing>,
    ) -> std::result::Result<(), Failure> {
        stream.send(&self.codec.hello())?;
        let begun = Instant::now();
        let (mut heard, mut pinged) = (begun, begun);
        let mut buffer = Vec::new();
        let (mut open, mut ready) = (false, false);
        let mut receipts: Vec<(u16, mpsc::SyncSender<bool>)> = Vec::new();
        loop {
            if shared.stop.load(Ordering::Acquire) {
                let _ = stream.send(&self.codec.bye());
                return Ok(());
            }
            while let Ok(message) = outgoing.try_recv() {
                if !ready {
                    let _ = message.sent.send(false);
                    continue;
                }
                let topic = message.topic.as_deref();
                let (bytes, id) = self.codec.encode(topic, &message.text);
                stream.send(&bytes)?;
                match id {
                    Some(id) => receipts.push((id, message.sent)),
                    None => drop(message.sent.send(true)),
                }
            }
            let now = Instant::now();
            if now.duration_since(pinged) >= PING {
                pinged = now;
                stream.send(&self.codec.ping())?;
            }
            // Leave the rest with the server until the card has caught up.
            if shared.full() {
                heard = now;
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            if stream.fill(&mut buffer)? {
                heard = now;
            } else if now.duration_since(heard) >= SILENCE {
                return Err(Failure::Offline);
            }
            while !shared.full()
                && let Some(event) = self.codec.decode(&mut buffer)?
            {
                match event {
                    Event::Answer(bytes) => stream.send(&bytes)?,
                    Event::Received(id) => {
                        if let Some(i) = receipts.iter().position(|(waiting, _)| *waiting == id) {
                            let _ = receipts.swap_remove(i).1.send(true);
                        }
                    }
                    Event::Open => open = true,
                    Event::Messages(messages) => {
                        for message in messages {
                            self.receive(message, stream, shared)?;
                        }
                    }
                }
                while open && self.steps.front().is_some_and(|step| step.0.is_empty()) {
                    self.step(stream)?;
                }
                if open && !ready && self.steps.is_empty() {
                    ready = true;
                    shared.change(|inbox| inbox.ready = true);
                }
            }
            if !ready && begun.elapsed() > GREETING {
                return Err("No answer".into());
            }
        }
    }

    fn step(&mut self, stream: &mut Stream) -> std::result::Result<(), Failure> {
        let Some((_, topic, text)) = self.steps.pop_front() else {
            return Ok(());
        };
        let (bytes, _) = self.codec.encode(topic.as_deref(), &text);
        stream.send(&bytes)
    }

    fn receive(
        &mut self,
        message: Value,
        stream: &mut Stream,
        shared: &Shared,
    ) -> std::result::Result<(), Failure> {
        let text = message.to_string();
        if let Some(token) = &self.token {
            if self.connection.over(&message) {
                return Err(Failure::Denied);
            }
            // Never hand the token to the script because the server repeated it.
            if text.contains(token) {
                return Err("Invalid response".into());
            }
        }
        // The greeting releases what was waiting for it, and is of no use to the script.
        if self.steps.front().is_some_and(|(after, ..)| {
            !after.is_empty()
                && after
                    .iter()
                    .all(|(path, value)| at(&message, path).is_some_and(|found| same(found, value)))
        }) {
            return self.step(stream);
        }
        shared.change(|inbox| {
            inbox.bytes += text.len();
            inbox.messages.push_back(message);
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests;
