//! The client side of MQTT 3.1.1. Every session starts clean, reads with QoS 0 and
//! publishes with QoS 1, so an action knows whether the broker has it.
use super::{Codec, Event, Failure, MESSAGE};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const KEEP_ALIVE: u16 = 60;

/// Whether a topic can be subscribed to, or without wildcards, published to.
pub(super) fn valid_topic(topic: &str, wildcards: bool) -> bool {
    let parts: Vec<_> = topic.split('/').collect();
    (1..=256).contains(&topic.len())
        && !topic.contains(char::is_control)
        && parts.iter().enumerate().all(|(i, part)| match *part {
            "+" => wildcards,
            "#" => wildcards && i + 1 == parts.len(),
            part => !part.contains(['+', '#']),
        })
}

fn matches(filter: &str, topic: &str) -> bool {
    let mut parts = topic.split('/');
    for wanted in filter.split('/') {
        match (wanted, parts.next()) {
            ("#", _) => return true,
            ("+", Some(_)) => {}
            (wanted, Some(part)) if wanted == part => {}
            _ => return false,
        }
    }
    parts.next().is_none()
}

fn text(value: &str, out: &mut Vec<u8>) {
    out.extend_from_slice(&(value.len() as u16).to_be_bytes());
    out.extend_from_slice(value.as_bytes());
}

fn packet(first: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![first];
    let mut length = body.len();
    loop {
        let more = length > 127;
        out.push((length % 128) as u8 | if more { 0x80 } else { 0 });
        length /= 128;
        if !more {
            break;
        }
    }
    out.extend_from_slice(body);
    out
}

/// The size of the header and of what follows it. `None` until both are known.
fn size(buffer: &[u8]) -> Result<Option<(usize, usize)>, Failure> {
    let mut length = 0;
    for (i, byte) in buffer.iter().skip(1).take(4).enumerate() {
        length |= usize::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok(Some((i + 2, length)));
        }
    }
    if buffer.len() > 4 {
        return Err("Not an MQTT server".into());
    }
    Ok(None)
}

pub(super) struct Mqtt {
    hello: Vec<u8>,
    topics: BTreeMap<String, String>,
    next: u16,
    greeted: bool,
    // What is left of a message too large to keep.
    skip: usize,
}

impl Mqtt {
    pub(super) fn new(username: &str, password: &str, topics: BTreeMap<String, String>) -> Self {
        let id: String = super::websocket::random::<8>()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        // Without a name, MQTT does not allow a password either.
        let login = !username.is_empty();
        let mut body = Vec::new();
        text("MQTT", &mut body);
        body.extend_from_slice(&[4, if login { 0xC2 } else { 0x02 }]);
        body.extend_from_slice(&KEEP_ALIVE.to_be_bytes());
        text(&format!("luma{id}"), &mut body);
        if login {
            text(username, &mut body);
            text(password, &mut body);
        }
        Self {
            hello: packet(0x10, &body),
            topics,
            next: 1,
            greeted: false,
            skip: 0,
        }
    }

    fn subscribe(&self) -> Vec<u8> {
        let mut body = vec![0, 1];
        for topic in self.topics.values() {
            text(topic, &mut body);
            body.push(0);
        }
        packet(0x82, &body)
    }

    fn published(&self, flags: u8, body: &[u8]) -> Option<Vec<Value>> {
        let length = usize::from(u16::from_be_bytes([*body.first()?, *body.get(1)?]));
        let topic = str::from_utf8(body.get(2..2 + length)?).ok()?;
        // Only a message sent with a higher QoS than requested would have a packet ID.
        if flags & 0x06 != 0 {
            return None;
        }
        // Images and other binary messages are not data a script can read.
        let Ok(payload) = str::from_utf8(&body[2 + length..]) else {
            return Some(vec![]);
        };
        let payload: Value = serde_json::from_str(payload).unwrap_or_else(|_| payload.into());
        Some(
            self.topics
                .iter()
                .filter(|(_, filter)| matches(filter, topic))
                .map(|(name, _)| json!({"name":name,"topic":topic,"payload":payload}))
                .collect(),
        )
    }
}

impl Codec for Mqtt {
    fn hello(&self) -> Vec<u8> {
        self.hello.clone()
    }

    fn decode(&mut self, buffer: &mut Vec<u8>) -> Result<Option<Event>, Failure> {
        loop {
            let skipped = self.skip.min(buffer.len());
            buffer.drain(..skipped);
            self.skip -= skipped;
            if self.skip > 0 {
                return Ok(None);
            }
            // Another kind of server may never send enough to complete a packet.
            if !self.greeted && buffer.first().is_some_and(|first| *first != 0x20) {
                return Err("Not an MQTT server".into());
            }
            let Some((head, length)) = size(buffer)? else {
                return Ok(None);
            };
            // A camera on the same topic must not end the connection for everything else.
            if length > MESSAGE + 256 {
                self.skip = head + length;
                continue;
            }
            if buffer.len() < head + length {
                return Ok(None);
            }
            let packet: Vec<u8> = buffer.drain(..head + length).collect();
            let body = &packet[head..];
            let event = match (packet[0] >> 4, body) {
                (2, [_, 0]) => {
                    self.greeted = true;
                    Event::Answer(self.subscribe())
                }
                (2, [_, 3]) => return Err(Failure::Offline),
                (2, [_, 4 | 5]) => return Err(Failure::Denied),
                (2, [_, code]) => return Err(Failure::Failed(format!("MQTT error {code}"))),
                (9, [_, _, codes @ ..]) => {
                    if codes.len() != self.topics.len() || codes.iter().any(|code| *code > 2) {
                        return Err("Topic refused".into());
                    }
                    Event::Open
                }
                (3, body) => Event::Messages(
                    self.published(packet[0], body)
                        .ok_or_else(|| Failure::from("Invalid MQTT message"))?,
                ),
                (4, [high, low]) => Event::Received(u16::from_be_bytes([*high, *low])),
                (13, _) => continue,
                _ => return Err("Not an MQTT server".into()),
            };
            return Ok(Some(event));
        }
    }

    fn encode(&mut self, topic: Option<&str>, message: &str) -> (Vec<u8>, Option<u16>) {
        self.next = self.next.checked_add(1).unwrap_or(2);
        let mut body = Vec::new();
        text(topic.unwrap_or_default(), &mut body);
        body.extend_from_slice(&self.next.to_be_bytes());
        body.extend_from_slice(message.as_bytes());
        (packet(0x32, &body), Some(self.next))
    }

    fn ping(&self) -> Vec<u8> {
        vec![0xC0, 0]
    }

    fn bye(&self) -> Vec<u8> {
        vec![0xE0, 0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Logged in, unless the test starts before that.
    fn open() -> Mqtt {
        Mqtt {
            greeted: true,
            ..client()
        }
    }

    fn client() -> Mqtt {
        let topics = [("lamp", "home/lamp"), ("all", "home/+"), ("x", "x/#")];
        let topics = topics.map(|(name, topic)| (name.to_owned(), topic.to_owned()));
        Mqtt::new("tv", "secret", topics.into())
    }

    fn publish(topic: &str, payload: &[u8]) -> Vec<u8> {
        let mut body = Vec::new();
        text(topic, &mut body);
        body.extend_from_slice(payload);
        packet(0x30, &body)
    }

    #[test]
    fn a_session_logs_in_subscribes_and_then_opens() {
        let mut client = client();
        let hello = client.hello();
        assert_eq!(hello[..12], *b"\x10\x2c\x00\x04MQTT\x04\xC2\x00\x3C");
        assert!(hello.ends_with(b"\x00\x02tv\x00\x06secret"));
        let anonymous = Mqtt::new("", "ignored", BTreeMap::new()).hello();
        assert_eq!(anonymous[9], 0x02);
        assert!(!anonymous.ends_with(b"ignored"));
        let mut buffer = vec![0x20, 2, 0, 0];
        let Ok(Some(Event::Answer(subscribe))) = client.decode(&mut buffer) else {
            panic!("the login was accepted");
        };
        assert_eq!(subscribe[0], 0x82);
        assert!(subscribe.windows(9).any(|bytes| bytes == b"home/lamp"));
        let mut buffer = vec![0x90, 5, 0, 1, 0, 0, 0];
        assert_eq!(client.decode(&mut buffer), Ok(Some(Event::Open)));
        for (answer, failure) in [
            (vec![0x20, 2, 0, 3], Failure::Offline),
            (vec![0x20, 2, 0, 4], Failure::Denied),
            (vec![0x20, 2, 0, 5], Failure::Denied),
            (vec![0x20, 2, 0, 1], "MQTT error 1".into()),
            (vec![0x90, 5, 0, 1, 0, 0x80, 0], "Topic refused".into()),
            (
                b"HTTP/1.1 400 Bad Request".to_vec(),
                "Not an MQTT server".into(),
            ),
            (
                vec![0x20, 0xff, 0xff, 0xff, 0xff],
                "Not an MQTT server".into(),
            ),
        ] {
            assert_eq!(
                Mqtt {
                    greeted: answer[0] == 0x90,
                    ..self::client()
                }
                .decode(&mut answer.clone()),
                Err(failure),
                "{answer:?}"
            );
        }
    }

    #[test]
    fn messages_name_every_topic_they_match() {
        let mut client = open();
        let mut buffer = publish("home/lamp", br#"{"state":"ON"}"#);
        buffer.extend(publish("home/door", b"open"));
        buffer.extend(publish("x", b"5"));
        buffer.extend(publish("home/camera", b"\xff\xd8\xff"));
        buffer.extend([0xD0, 0]);
        let mut all = Vec::new();
        while let Some(event) = client.decode(&mut buffer).unwrap() {
            let Event::Messages(messages) = event else {
                panic!("{event:?}");
            };
            all.extend(messages);
        }
        let lamp = json!({"state":"ON"});
        assert_eq!(
            all,
            [
                json!({"name":"all","topic":"home/lamp","payload":lamp}),
                json!({"name":"lamp","topic":"home/lamp","payload":lamp}),
                json!({"name":"all","topic":"home/door","payload":"open"}),
                json!({"name":"x","topic":"x","payload":5}),
            ]
        );
        assert!(buffer.is_empty());
    }

    #[test]
    fn oversized_messages_are_passed_over_and_broken_ones_are_not() {
        let mut client = open();
        let mut bytes = publish("home/lamp", &vec![b'x'; MESSAGE * 3]);
        bytes.extend(publish("home/lamp", b"1"));
        let mut buffer = Vec::new();
        let mut found = Vec::new();
        for part in bytes.chunks(1000) {
            buffer.extend_from_slice(part);
            found.extend(client.decode(&mut buffer).unwrap());
            assert!(buffer.len() <= 2000);
        }
        let [Event::Messages(messages)] = found.as_slice() else {
            panic!("{found:?}");
        };
        assert_eq!(messages[1]["payload"], 1);
        // A topic longer than its packet, and a QoS nobody asked for.
        for bytes in [vec![0x30, 3, 0, 9, b'a'], vec![0x32, 5, 0, 1, b'a', 0, 1]] {
            assert!(client.decode(&mut bytes.clone()).is_err());
        }
    }

    #[test]
    fn publishing_asks_for_a_receipt() {
        let mut client = open();
        let (bytes, id) = client.encode(Some("home/lamp/set"), "ON");
        assert_eq!(bytes, *b"\x32\x13\x00\x0dhome/lamp/set\x00\x02ON");
        assert_eq!(id, Some(2));
        assert_eq!(
            client.decode(&mut vec![0x40, 2, 0, 2]),
            Ok(Some(Event::Received(2)))
        );
        client.next = u16::MAX;
        // Zero is not a valid ID, and one belongs to the subscription.
        assert_eq!(client.encode(Some("a"), "b").1, Some(2));
        let (long, _) = client.encode(Some("a"), &"x".repeat(200));
        assert_eq!(long[..3], [0x32, 0xCD, 0x01]);
    }

    #[test]
    fn topics_are_checked_before_they_are_sent() {
        for topic in ["a", "a/b c/ü", "/a", "a//b", "$SYS/broker"] {
            assert!(
                valid_topic(topic, false) && valid_topic(topic, true),
                "{topic}"
            );
        }
        for filter in ["#", "+", "a/#", "a/+/b", "+/+"] {
            assert!(
                valid_topic(filter, true) && !valid_topic(filter, false),
                "{filter}"
            );
        }
        for wrong in ["", "a/#/b", "a#", "a+/b", "a\0b", "a\nb", &"x".repeat(257)] {
            assert!(!valid_topic(wrong, true), "{wrong}");
        }
        for (filter, topic, expected) in [
            ("a/b", "a/b", true),
            ("a/b", "a/b/c", false),
            ("a/b/c", "a/b", false),
            ("a/+", "a/b", true),
            ("a/+", "a", false),
            ("a/+", "a/b/c", false),
            ("a/#", "a", true),
            ("a/#", "a/b/c", true),
            ("a/#", "ab", false),
            ("#", "a/b", true),
        ] {
            assert_eq!(matches(filter, topic), expected, "{filter} {topic}");
        }
    }
}
