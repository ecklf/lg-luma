//! The client side of RFC 6455, for text messages up to 64 KiB.
use super::{Codec, Event, Failure, MESSAGE};
use crate::feed::Scheme;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::Value;
use ureq::http::Uri;

const HEADERS: usize = 8 * 1024;

pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let value = chunk.iter().enumerate().fold(0u32, |value, (index, byte)| {
            value | (u32::from(*byte) << (16 - 8 * index))
        });
        for index in 0..4 {
            if index <= chunk.len() {
                out.push(ALPHABET[(value >> (18 - 6 * index)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// One final frame, masked as a client must.
pub fn frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut frame = vec![0x80 | opcode];
    match payload.len() {
        length @ 0..=125 => frame.push(0x80 | length as u8),
        length @ 126..=0xffff => {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(length as u16).to_be_bytes());
        }
        length => {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(length as u64).to_be_bytes());
        }
    }
    frame.extend_from_slice(&mask);
    frame.extend(
        payload
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ mask[index % 4]),
    );
    frame
}

pub(super) fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .expect("the system has randomness");
    bytes
}

fn accepts(key: &str) -> String {
    use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
    let text = format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64(digest(&SHA1_FOR_LEGACY_USE_ONLY, text.as_bytes()).as_ref())
}

pub(super) struct WebSocket {
    hello: String,
    key: String,
    open: bool,
    // The parts of a message that arrives in several frames, and whether it is text.
    partial: Option<(bool, Vec<u8>)>,
}

impl WebSocket {
    pub(super) fn new(url: &Uri, scheme: Scheme, token: &str) -> Self {
        let key = base64(&random::<16>());
        let path = url.path_and_query().map_or("/", |path| path.as_str());
        let host = url.authority().map_or("", |host| host.as_str());
        let (name, value) = scheme.header(token);
        let hello = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nUser-Agent: LumaNative\r\n\
             {name}: {value}\r\n\r\n"
        );
        Self {
            hello,
            key,
            open: false,
            partial: None,
        }
    }

    /// The server's answer to the request to switch protocols.
    fn upgraded(&self, head: &str) -> Result<(), Failure> {
        let mut lines = head.split("\r\n");
        let status = lines.next().unwrap_or_default();
        let code = status
            .strip_prefix("HTTP/1.1 ")
            .and_then(|rest| rest.get(..3))
            .filter(|code| code.bytes().all(|b| b.is_ascii_digit()));
        match code {
            Some("101") => {}
            Some("401") => return Err(Failure::Denied),
            Some(code) => return Err(Failure::Failed(format!("HTTP {code}"))),
            None => return Err("Not a WebSocket server".into()),
        }
        let expected = accepts(&self.key);
        let valid = lines
            .filter_map(|line| line.split_once(':'))
            .any(|(name, value)| {
                name.eq_ignore_ascii_case("sec-websocket-accept") && value.trim() == expected
            });
        if valid {
            Ok(())
        } else {
            Err("Not a WebSocket server".into())
        }
    }

    /// `None` until a whole frame has arrived.
    fn frame(buffer: &mut Vec<u8>) -> Result<Option<(bool, u8, Vec<u8>)>, Failure> {
        let &[first, second, ..] = buffer.as_slice() else {
            return Ok(None);
        };
        // Luma asks for no extensions, and a server never masks.
        if first & 0x70 != 0 || second & 0x80 != 0 {
            return Err("Invalid WebSocket message".into());
        }
        let (start, length) = match second & 0x7f {
            126 => match buffer.get(2..4) {
                Some(bytes) => (4, u64::from(u16::from_be_bytes([bytes[0], bytes[1]]))),
                None => return Ok(None),
            },
            127 => match buffer.get(2..10).and_then(|bytes| bytes.try_into().ok()) {
                Some(bytes) => (10, u64::from_be_bytes(bytes)),
                None => return Ok(None),
            },
            length => (2, u64::from(length)),
        };
        if length > MESSAGE as u64 {
            return Err("Message too large".into());
        }
        let end = start + length as usize;
        if buffer.len() < end {
            return Ok(None);
        }
        let payload = buffer[start..end].to_vec();
        buffer.drain(..end);
        Ok(Some((first & 0x80 != 0, first & 0x0f, payload)))
    }
}

impl Codec for WebSocket {
    fn hello(&self) -> Vec<u8> {
        self.hello.clone().into_bytes()
    }

    fn decode(&mut self, buffer: &mut Vec<u8>) -> Result<Option<Event>, Failure> {
        if !self.open {
            let Some(end) = buffer.windows(4).position(|bytes| bytes == b"\r\n\r\n") else {
                return if buffer.len() > HEADERS {
                    Err("Not a WebSocket server".into())
                } else {
                    Ok(None)
                };
            };
            self.upgraded(&String::from_utf8_lossy(&buffer[..end]))?;
            buffer.drain(..end + 4);
            self.open = true;
            return Ok(Some(Event::Open));
        }
        while let Some((last, opcode, payload)) = Self::frame(buffer)? {
            match opcode {
                0x0..=0x2 => {
                    let (text, mut message) = match (opcode, self.partial.take()) {
                        (0, Some(partial)) => partial,
                        (0, None) | (_, Some(_)) => return Err("Invalid WebSocket message".into()),
                        (opcode, None) => (opcode == 1, Vec::new()),
                    };
                    if message.len() + payload.len() > MESSAGE {
                        return Err("Message too large".into());
                    }
                    message.extend_from_slice(&payload);
                    if !last {
                        self.partial = Some((text, message));
                    } else if text {
                        let text = String::from_utf8(message)
                            .map_err(|_| Failure::from("Invalid WebSocket message"))?;
                        let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
                        return Ok(Some(Event::Messages(vec![value])));
                    }
                }
                0x8 => return Err(Failure::Offline),
                0x9 => return Ok(Some(Event::Answer(frame(0xA, &payload, random())))),
                _ => {}
            }
        }
        Ok(None)
    }

    fn encode(&mut self, _topic: Option<&str>, text: &str) -> (Vec<u8>, Option<u16>) {
        (frame(0x1, text.as_bytes(), random()), None)
    }

    fn ping(&self) -> Vec<u8> {
        frame(0x9, b"", random())
    }

    fn bye(&self) -> Vec<u8> {
        frame(0x8, &1000u16.to_be_bytes(), random())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn socket() -> WebSocket {
        let url = "http://192.168.1.20:8123/api/websocket?a=1"
            .parse()
            .unwrap();
        WebSocket::new(&url, Scheme::Bearer, "secret")
    }

    fn opened() -> WebSocket {
        let mut socket = socket();
        socket.open = true;
        socket
    }

    fn text(first: u8, payload: &str) -> Vec<u8> {
        let mut bytes = vec![first];
        match payload.len() {
            length @ 0..=125 => bytes.push(length as u8),
            length @ 126..=0xffff => {
                bytes.push(126);
                bytes.extend_from_slice(&(length as u16).to_be_bytes());
            }
            length => {
                bytes.push(127);
                bytes.extend_from_slice(&(length as u64).to_be_bytes());
            }
        }
        bytes.extend_from_slice(payload.as_bytes());
        bytes
    }

    #[test]
    fn the_handshake_carries_the_token_and_needs_the_right_answer() {
        // The example of RFC 6455, section 1.3.
        assert_eq!(
            accepts("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
        let mut socket = socket();
        let hello = String::from_utf8(socket.hello()).unwrap();
        assert!(
            hello.starts_with("GET /api/websocket?a=1 HTTP/1.1\r\nHost: 192.168.1.20:8123\r\n")
        );
        assert!(hello.contains("\r\nAuthorization: Bearer secret\r\n"));
        assert!(hello.ends_with("\r\n\r\n"));
        let answer = format!(
            "HTTP/1.1 101 Switching Protocols\r\nsec-websocket-accept: {}\r\n\r\n",
            accepts(&socket.key)
        );
        let mut buffer = answer.into_bytes();
        let rest = buffer.split_off(20);
        assert!(socket.decode(&mut buffer).unwrap().is_none());
        buffer.extend(rest);
        // The first message can arrive together with the answer.
        buffer.extend(text(0x81, r#"{"type":"auth_required"}"#));
        assert!(matches!(
            socket.decode(&mut buffer).unwrap(),
            Some(Event::Open)
        ));
        assert_eq!(
            socket.decode(&mut buffer).unwrap(),
            Some(Event::Messages(vec![json!({"type":"auth_required"})]))
        );
        assert!(buffer.is_empty());
    }

    #[test]
    fn a_refused_or_wrong_handshake_says_why() {
        for (answer, failure) in [
            ("HTTP/1.1 401 Unauthorized\r\n\r\n", Failure::Denied),
            ("HTTP/1.1 404 Not Found\r\n\r\n", "HTTP 404".into()),
            ("HTTP/1.1 200 OK\r\n\r\n", "HTTP 200".into()),
            ("SSH-2.0-OpenSSH\r\n\r\n", "Not a WebSocket server".into()),
            (
                "HTTP/1.1 101 Switching\r\nSec-WebSocket-Accept: wrong\r\n\r\n",
                "Not a WebSocket server".into(),
            ),
        ] {
            let mut buffer = answer.as_bytes().to_vec();
            assert_eq!(socket().decode(&mut buffer), Err(failure), "{answer}");
        }
        let mut endless = vec![b'x'; HEADERS + 1];
        assert!(socket().decode(&mut endless).is_err());
    }

    #[test]
    fn messages_arrive_in_pieces_with_control_frames_between() {
        let mut socket = opened();
        let mut bytes = text(0x01, r#"{"a":"#);
        bytes.extend(text(0x89, "hi"));
        bytes.extend(text(0x8A, ""));
        bytes.extend(text(0x80, "1}"));
        // Whatever the packets look like, the result is the same.
        let mut buffer = Vec::new();
        let mut events = Vec::new();
        for byte in bytes {
            buffer.push(byte);
            while let Some(event) = socket.decode(&mut buffer).unwrap() {
                events.push(event);
            }
        }
        let [Event::Answer(pong), Event::Messages(message)] = events.as_slice() else {
            panic!("{events:?}");
        };
        assert_eq!(pong[..2], [0x8A, 0x82]);
        assert_eq!(message, &[json!({"a":1})]);
        let long = format!("\"{}\"", "x".repeat(40_000));
        let mut buffer = text(0x81, &long);
        assert_eq!(
            socket.decode(&mut buffer).unwrap(),
            Some(Event::Messages(vec![json!("x".repeat(40_000))]))
        );
        let mut plain = text(0x81, "hello");
        assert_eq!(
            socket.decode(&mut plain).unwrap(),
            Some(Event::Messages(vec![json!("hello")]))
        );
        // Binary messages are not data a script can read.
        assert_eq!(socket.decode(&mut text(0x82, "x")).unwrap(), None);
    }

    #[test]
    fn broken_and_oversized_messages_end_the_connection() {
        let mut fragments = text(0x01, &"x".repeat(40_000));
        fragments.extend(text(0x80, &"x".repeat(40_000)));
        for bytes in [
            text(0x81, &"x".repeat(MESSAGE + 1)),
            fragments,
            text(0xC1, "compressed"),
            text(0x80, "continues nothing"),
            [text(0x01, "a"), text(0x81, "b")].concat(),
            frame(1, b"masked", [1, 2, 3, 4]),
            vec![0x81, 2, 0xff, 0xfe],
        ] {
            assert!(matches!(
                opened().decode(&mut bytes.clone()),
                Err(Failure::Failed(_))
            ));
        }
        assert_eq!(opened().decode(&mut text(0x88, "")), Err(Failure::Offline));
    }
}
