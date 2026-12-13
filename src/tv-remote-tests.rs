use super::*;
use std::net::TcpListener;

#[test]
fn base64_matches_the_websocket_rfc_example() {
    assert_eq!(base64(b"the sample nonce"), "dGhlIHNhbXBsZSBub25jZQ==");
    assert_eq!(base64(b"ab"), "YWI=");
    assert_eq!(base64(b"abc"), "YWJj");
}

#[test]
fn client_frames_are_masked_and_sized() {
    let mask = [1, 2, 3, 4];
    let small = frame(0x1, b"hi", mask);
    assert_eq!(&small[..2], &[0x81, 0x82]);
    assert_eq!(&small[2..6], &mask);
    assert_eq!(&small[6..], &[b'h' ^ 1, b'i' ^ 2]);
    let medium = frame(0x1, &[0; 300], mask);
    assert_eq!(&medium[..4], &[0x81, 0x80 | 126, 1, 44]);
}

#[test]
fn pointer_socket_paths_are_reached_on_the_local_port() {
    assert_eq!(
        socket_path("wss://192.168.1.5:3001/resources/abc/netinput.pointer.sock"),
        "/resources/abc/netinput.pointer.sock"
    );
    assert_eq!(socket_path("ws://127.0.0.1:3000/x"), "/x");
}

#[test]
fn page_buttons_map_to_tv_button_names() {
    assert_eq!(button("ok"), Some("ENTER"));
    assert_eq!(button("volume_up"), Some("VOLUMEUP"));
    assert_eq!(button("reboot"), None);
}

/// A tiny server: handshake, then one masked text frame in, one unmasked frame out.
#[test]
fn socket_round_trips_text_with_a_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut request = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            request.push_str(&line);
            if line == "\r\n" {
                break;
            }
        }
        assert!(request.starts_with("GET /path HTTP/1.1\r\n"));
        assert!(request.contains("Upgrade: websocket"));
        stream
            .write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n")
            .unwrap();
        let mut head = [0; 2];
        reader.read_exact(&mut head).unwrap();
        assert_eq!(head[0], 0x81);
        let length = usize::from(head[1] & 0x7f);
        let mut mask = [0; 4];
        reader.read_exact(&mut mask).unwrap();
        let mut payload = vec![0; length];
        reader.read_exact(&mut payload).unwrap();
        let text: Vec<u8> = payload
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ mask[index % 4])
            .collect();
        assert_eq!(text, b"hello");
        stream.write_all(&[0x81, 5]).unwrap();
        stream.write_all(b"world").unwrap();
    });
    let mut socket = Socket::connect(&address, "/path").unwrap();
    socket.send_text("hello").unwrap();
    assert_eq!(socket.read_text().unwrap(), "world");
    server.join().unwrap();
}

#[test]
fn a_connection_the_tv_closed_is_noticed_before_the_next_press() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let stream = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (peer, _) = listener.accept().unwrap();
    let socket = Socket {
        reader: std::io::BufReader::new(stream.try_clone().unwrap()),
        stream,
    };
    assert!(socket.idle_and_open());

    // A ping (or anything else) waiting unread also starts a fresh connection.
    let mut writer = peer.try_clone().unwrap();
    std::io::Write::write_all(&mut writer, &[0x89, 0]).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(!socket.idle_and_open());

    drop((writer, peer));
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(!socket.idle_and_open());
}

#[test]
fn readings_understand_nested_and_flat_volume_answers() {
    let nested = serde_json::json!({
        "volumeStatus": { "volume": 15, "maxVolume": 100, "muteStatus": false }
    });
    let flat = serde_json::json!({ "volume": 7, "mute": true });
    let screen_off = serde_json::json!({ "state": "Screen Off" });
    let active = serde_json::json!({ "state": "Active" });
    assert_eq!(
        reading(&nested, &screen_off),
        Reading {
            volume: 15,
            max_volume: 100,
            muted: false,
            screen_off: true
        }
    );
    assert_eq!(
        reading(&flat, &active),
        Reading {
            volume: 7,
            max_volume: 100,
            muted: true,
            screen_off: false
        }
    );
}

/// A stand-in for the TV's remote interface: accepts one WebSocket connection.
fn accept(listener: &TcpListener) -> (std::net::TcpStream, BufReader<std::net::TcpStream>) {
    let (stream, _) = listener.accept().unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line == "\r\n" {
            break;
        }
    }
    let mut writer = stream.try_clone().unwrap();
    writer
        .write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n")
        .unwrap();
    (stream, reader)
}

/// One masked client frame, as text.
fn receive(reader: &mut BufReader<std::net::TcpStream>) -> serde_json::Value {
    let mut head = [0; 2];
    reader.read_exact(&mut head).unwrap();
    let length = match head[1] & 0x7f {
        126 => {
            let mut bytes = [0; 2];
            reader.read_exact(&mut bytes).unwrap();
            usize::from(u16::from_be_bytes(bytes))
        }
        length => usize::from(length),
    };
    let mut mask = [0; 4];
    reader.read_exact(&mut mask).unwrap();
    let mut payload = vec![0; length];
    reader.read_exact(&mut payload).unwrap();
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[index % 4];
    }
    serde_json::from_slice(&payload).unwrap()
}

fn reply(mut stream: &std::net::TcpStream, message: &serde_json::Value) {
    let text = message.to_string();
    let mut frame = vec![0x81];
    if text.len() < 126 {
        frame.push(text.len() as u8);
    } else {
        frame.push(126);
        frame.extend_from_slice(&(text.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(text.as_bytes());
    stream.write_all(&frame).unwrap();
}

fn fake_tv() -> (TcpListener, &'static str, std::path::PathBuf) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address: &'static str =
        Box::leak(listener.local_addr().unwrap().to_string().into_boxed_str());
    let key = std::env::temp_dir().join(format!(
        "luma-tv-remote-key-{}-{}",
        std::process::id(),
        listener.local_addr().unwrap().port()
    ));
    let _ = std::fs::remove_file(&key);
    (listener, address, key)
}

fn next_status(service: &Service) -> Status {
    service
        .receiver
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("status")
}

#[test]
fn an_unanswered_allow_prompt_does_not_stay_on_the_page() {
    let (listener, address, key) = fake_tv();
    let tv = thread::spawn(move || {
        let (stream, mut reader) = accept(&listener);
        assert_eq!(receive(&mut reader)["type"], "register");
        reply(
            &stream,
            &serde_json::json!({ "type": "response", "id": "register", "payload": { "pairingType": "PROMPT" } }),
        );
        // Nobody answers; the TV closes the prompt.
        stream.shutdown(std::net::Shutdown::Both).unwrap();
    });
    let mut service = Service::at(address, key.clone(), true);
    service.set_enabled(true);
    assert_eq!(next_status(&service), Status::Confirm);
    assert_eq!(next_status(&service), Status::Unavailable);
    tv.join().unwrap();
    let _ = std::fs::remove_file(key);
}

#[test]
fn typed_text_is_not_sent_twice_when_the_reply_is_lost() {
    let (listener, address, key) = fake_tv();
    let tv = thread::spawn(move || {
        let (control, mut reader) = accept(&listener);
        assert_eq!(receive(&mut reader)["type"], "register");
        reply(
            &control,
            &serde_json::json!({ "type": "registered", "id": "register", "payload": { "client-key": "k" } }),
        );
        let request = receive(&mut reader);
        assert!(
            request["uri"]
                .as_str()
                .unwrap()
                .ends_with("getPointerInputSocket")
        );
        reply(
            &control,
            &serde_json::json!({ "type": "response", "id": request["id"], "payload": { "socketPath": "ws://tv:3001/pointer" } }),
        );
        let (pointer, _) = accept(&listener);
        // The text arrives, then the connection drops before the TV answers.
        let request = receive(&mut reader);
        assert!(request["uri"].as_str().unwrap().ends_with("insertText"));
        control.shutdown(std::net::Shutdown::Both).unwrap();
        pointer.shutdown(std::net::Shutdown::Both).unwrap();
        // No second connection comes to send the text again.
        listener.set_nonblocking(true).unwrap();
        thread::sleep(std::time::Duration::from_millis(500));
        listener.accept().is_err()
    });
    let mut service = Service::at(address, key.clone(), true);
    service.set_enabled(true);
    assert_eq!(next_status(&service), Status::Ready);
    service.send(Command::Text("hello".into()), None);
    assert!(tv.join().unwrap(), "the text was sent again");
    let _ = std::fs::remove_file(key);
}

#[test]
fn commands_wait_in_a_bounded_queue() {
    let (_listener, address, key) = fake_tv();
    let service = Service::at(address, key, false);
    // However far behind the TV's interface is, sending never holds up the launcher.
    for _ in 0..QUEUE * 4 {
        service.send(Command::Button("UP"), None);
    }
}
