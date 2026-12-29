use super::*;
use crate::{Command, Manifest, Plan, Source};
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
};

const HOME: &str = r#"
    name="Lights",
    connection={server="lan", token="bearer", expired={type={"auth_invalid"}}},
    live={path="/api/websocket", send={
        {after={type="auth_required"}, message={type="auth", access_token="{token}"}},
        {after={type="auth_ok"}, message={id=1, type="subscribe_entities", entity_ids={"light.a"}}}
    }},
    render=function() return ui.card{ui.button{label="On", action={message={type="turn_on"}}}} end,"#;
const BROKER: &str = r#"
    name="Lamp", connection={server="lan", protocol="mqtt"},
    live={topics={lamp="home/lamp"}, send={{topic="home/lamp/get", message={state=""}}}},
    render=function()
        return ui.card{ui.button{label="On", action={topic="home/lamp/set", message="ON"}}}
    end,"#;

/// The widget, what it wants now, and what its button sends.
fn plan(fields: &str) -> (Manifest, Plan, Command) {
    let source = Source {
        code: format!("return {{size={{1,1}},{fields}}}"),
        ..Default::default()
    };
    let manifest = source.inspect().unwrap();
    let plan = source.plan(&json!({}), &json!({})).unwrap();
    let frame = source
        .render_frame(&json!({}), &json!({}), &json!({}))
        .unwrap();
    let command = frame.actions.into_values().next().unwrap();
    (manifest, plan, command)
}

/// One session against `serve` on a loopback socket, which no real connection may use.
fn session(
    fields: &str,
    serve: impl FnOnce(TcpStream) + Send + 'static,
    check: impl FnOnce(&Shared, &Sender, &Message),
) -> std::result::Result<(), Failure> {
    let (manifest, plan, command) = plan(fields);
    let connection = manifest.connection.unwrap();
    let values = Values::new();
    let access = Access {
        connection: &connection,
        server: if connection.mqtt() {
            "mqtt://192.168.1.20:1883"
        } else {
            "http://192.168.1.20:8123"
        },
        token: "test-token",
        username: connection.mqtt().then_some("tv"),
        values: &values,
    };
    let Command::Message(message) = &command else {
        panic!("a message, not a request");
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        serve(stream);
    });
    let (mut session, ..) = Session::new(&access, plan.live.as_ref().unwrap())
        .ok()
        .unwrap();
    let tcp = TcpStream::connect(address).unwrap();
    let mut stream = Stream::Plain(tcp);
    stream.prepare().unwrap();
    let shared = Arc::<Shared>::default();
    let (outgoing, receiver) = mpsc::channel();
    let sender = Sender {
        outgoing,
        values: Arc::default(),
    };
    let inbox = shared.clone();
    let client = thread::spawn(move || session.run(&mut stream, &inbox, &receiver));
    check(&shared, &sender, message);
    let result = client.join().unwrap();
    server.join().unwrap();
    result
}

fn wait(shared: &Shared, done: impl Fn(&Inbox) -> bool) {
    let start = Instant::now();
    while !done(&shared.inbox()) {
        assert!(start.elapsed() < Duration::from_secs(3), "timed out");
        thread::sleep(Duration::from_millis(5));
    }
}

fn upgrade(stream: &TcpStream) -> BufReader<TcpStream> {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut key = String::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if let Some(value) = line.strip_prefix("Sec-WebSocket-Key: ") {
            key = value.trim().to_owned();
        }
        if line == "\r\n" {
            break;
        }
    }
    let accept = {
        use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
        let text = format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
        base64(digest(&SHA1_FOR_LEGACY_USE_ONLY, text.as_bytes()).as_ref())
    };
    write!(
        &mut &*stream,
        "HTTP/1.1 101 Switching Protocols\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    )
    .unwrap();
    reader
}

fn say(mut stream: &TcpStream, message: Value) {
    let text = message.to_string();
    assert!(text.len() < 126);
    stream.write_all(&[0x81, text.len() as u8]).unwrap();
    stream.write_all(text.as_bytes()).unwrap();
}

/// A masked frame from the client, with its opcode.
fn hear(reader: &mut impl Read) -> (u8, Vec<u8>) {
    let mut head = [0; 2];
    reader.read_exact(&mut head).unwrap();
    assert!(head[1] & 0x80 != 0 && head[1] & 0x7f < 126);
    let mut mask = [0; 4];
    reader.read_exact(&mut mask).unwrap();
    let mut payload = vec![0; usize::from(head[1] & 0x7f)];
    reader.read_exact(&mut payload).unwrap();
    for (i, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[i % 4];
    }
    (head[0] & 0xf, payload)
}

fn hear_json(reader: &mut impl Read) -> Value {
    serde_json::from_slice(&hear(reader).1).unwrap()
}

#[test]
fn a_websocket_greets_subscribes_receives_and_sends() {
    let result = session(
        HOME,
        |stream| {
            let mut reader = upgrade(&stream);
            say(&stream, json!({"type":"auth_required"}));
            assert_eq!(
                hear_json(&mut reader),
                json!({"type":"auth","access_token":"test-token"})
            );
            say(&stream, json!({"type":"auth_ok"}));
            assert_eq!(hear_json(&mut reader)["type"], "subscribe_entities");
            say(&stream, json!({"type":"event","n":1}));
            say(&stream, json!({"type":"event","n":2}));
            assert_eq!(hear_json(&mut reader), json!({"type":"turn_on"}));
            // Luma says goodbye before it hangs up.
            assert_eq!(hear(&mut reader), (8, vec![0x03, 0xE8]));
        },
        |shared, sender, message| {
            wait(shared, |inbox| inbox.ready && inbox.messages.len() == 2);
            // Greetings never reach the script.
            let numbers: Vec<_> = shared
                .inbox()
                .messages
                .iter()
                .map(|m| m["n"].clone())
                .collect();
            assert_eq!(numbers, [1, 2]);
            assert!(shared.fresh.load(Ordering::Acquire));
            assert!(sender.send(message));
            shared.stop.store(true, Ordering::Release);
        },
    );
    assert_eq!(result, Ok(()));
}

#[test]
fn a_refused_token_and_a_reflected_one_both_end_the_session() {
    for (reply, failure) in [
        (json!({"type":"auth_invalid"}), Failure::Denied),
        (json!({"echo":"test-token"}), "Invalid response".into()),
    ] {
        let result = session(
            HOME,
            move |stream| {
                let mut reader = upgrade(&stream);
                say(&stream, json!({"type":"auth_required"}));
                hear(&mut reader);
                say(&stream, reply);
            },
            // Nothing can be sent before the server accepted the token.
            |_, sender, message| assert!(!sender.send(message)),
        );
        assert_eq!(result, Err(failure));
    }
}

#[test]
fn a_dropped_connection_is_offline_and_fails_what_was_waiting() {
    let result = session(
        BROKER,
        |mut stream| {
            let mut buffer = [0; 256];
            let _ = stream.read(&mut buffer).unwrap();
            stream.write_all(&[0x20, 2, 0, 0]).unwrap();
            let _ = stream.read(&mut buffer).unwrap();
            stream.write_all(&[0x90, 3, 0, 1, 0]).unwrap();
            // The question for the current state, then an action that is never confirmed.
            let mut seen = Vec::new();
            while !seen.windows(2).any(|bytes| bytes == b"ON") {
                let count = stream.read(&mut buffer).unwrap();
                seen.extend_from_slice(&buffer[..count]);
            }
            assert!(seen.windows(13).any(|bytes| bytes == b"home/lamp/get"));
        },
        |shared, sender, message| {
            wait(shared, |inbox| inbox.ready);
            assert!(!sender.send(message));
        },
    );
    assert_eq!(result, Err(Failure::Offline));
}

#[test]
fn an_mqtt_action_waits_for_the_brokers_receipt() {
    let result = session(
        BROKER,
        |mut stream| {
            let mut buffer = [0; 256];
            let _ = stream.read(&mut buffer).unwrap();
            stream.write_all(&[0x20, 2, 0, 0]).unwrap();
            let _ = stream.read(&mut buffer).unwrap();
            stream.write_all(&[0x90, 3, 0, 1, 0]).unwrap();
            stream.write_all(b"\x30\x0d\x00\x09home/lampON").unwrap();
            let mut seen = Vec::new();
            while !seen.windows(2).any(|bytes| bytes == b"ON") {
                let count = stream.read(&mut buffer).unwrap();
                seen.extend_from_slice(&buffer[..count]);
            }
            // The first ID went to the question sent after connecting.
            stream.write_all(&[0x40, 2, 0, 2, 0x40, 2, 0, 3]).unwrap();
            while stream.read(&mut buffer).unwrap() > 0 {}
        },
        |shared, sender, message| {
            wait(shared, |inbox| inbox.ready && inbox.messages.len() == 1);
            assert_eq!(shared.inbox().messages[0]["payload"], "ON");
            assert!(sender.send(message));
            shared.stop.store(true, Ordering::Release);
        },
    );
    assert_eq!(result, Ok(()));
}

#[test]
fn a_flood_waits_at_the_server_instead_of_filling_memory() {
    const SENT: usize = WAITING * 3;
    let result = session(
        HOME,
        |stream| {
            let mut reader = upgrade(&stream);
            say(&stream, json!({"type":"auth_required"}));
            hear(&mut reader);
            say(&stream, json!({"type":"auth_ok"}));
            hear(&mut reader);
            for n in 0..SENT {
                say(&stream, json!({"n":n}));
            }
            assert_eq!(hear(&mut reader).0, 8);
        },
        |shared, _, _| {
            let mut all = Vec::new();
            while all.len() < SENT {
                wait(shared, |inbox| !inbox.messages.is_empty());
                thread::sleep(Duration::from_millis(20));
                let mut inbox = shared.inbox();
                assert!(inbox.messages.len() <= WAITING);
                all.extend(inbox.messages.drain(..).map(|m| m["n"].as_u64().unwrap()));
                inbox.bytes = 0;
            }
            assert!(all.iter().copied().eq(0..SENT as u64));
            shared.stop.store(true, Ordering::Release);
        },
    );
    assert_eq!(result, Ok(()));
}

#[test]
fn a_link_only_opens_to_the_server_it_was_approved_for() {
    let (manifest, plan, _) = plan(HOME);
    let connection = manifest.connection.unwrap();
    let live = plan.live.unwrap();
    for server in [
        "http://127.0.0.1:8123",
        "https://example.org",
        "mqtt://192.168.1.20:1883",
    ] {
        let access = Access {
            connection: &connection,
            server,
            token: "test-token",
            username: None,
            values: &Values::new(),
        };
        let link = Link::open(&access, &live);
        let start = Instant::now();
        let failure = loop {
            assert!(start.elapsed() < Duration::from_secs(3));
            if let (_, Some(failure)) = link.take() {
                break failure;
            }
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(failure, "Invalid connection".into(), "{server}");
        assert!(!link.ready() && link.follows(&live));
    }
}
