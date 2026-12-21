use super::*;
use std::net::TcpListener;

#[test]
fn connection_diagnostics_are_bounded_and_remove_client_keys_and_control_codes() {
    let (_listener, _address, key) = fake_tv();
    std::fs::write(&key, "private-client-key\n").unwrap();
    let error = format!(
        "registration: private-client-key\u{1b}\u{0}\n{}",
        "x".repeat(2000)
    );
    let safe = diagnostic(&error, &key);
    assert!(safe.contains("[redacted]"));
    assert!(!safe.contains("private-client-key"));
    assert!(!safe.contains('\u{1b}'));
    assert!(!safe.contains('\0'));
    assert!(safe.chars().count() <= 1024);
    let _ = std::fs::remove_file(key);
}

#[test]
fn connection_failures_remain_available_until_control_is_disabled() {
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let address: &'static str =
        Box::leak(closed.local_addr().unwrap().to_string().into_boxed_str());
    drop(closed);
    let (_listener, _unused, key) = fake_tv();
    let mut service = Service::at(address, key, true);
    service.set_enabled(true);
    assert_eq!(next_status(&service), Status::Unavailable);
    let detail = service.diagnostic().unwrap();
    assert!(detail.contains(address));
    assert!(detail.contains("connect/upgrade"));
    service.set_enabled(false);
    assert_eq!(next_status(&service), Status::Off);
    assert!(service.diagnostic().is_none());
}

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
        assert_eq!(
            request.matches("\r\nOrigin: http://localhost\r\n").count(),
            1
        );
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
    let mut socket = Socket {
        reader: std::io::BufReader::new(Transport::Plain(stream)),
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
fn websocket_close_diagnostics_preserve_codes_and_reasons() {
    for (payload, expected) in [
        (
            [&1008_u16.to_be_bytes()[..], b"invalid origin"].concat(),
            "Remote interface closed (code 1008: invalid origin)",
        ),
        (
            1002_u16.to_be_bytes().to_vec(),
            "Remote interface closed (code 1002)",
        ),
        (vec![], "Remote interface closed (no close code)"),
        (vec![3], "Remote interface closed (invalid close payload)"),
        (
            vec![3, 240, 255],
            "Remote interface closed (code 1008: \u{fffd})",
        ),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = thread::spawn(move || {
            let (mut stream, _) = accept(&listener);
            stream.write_all(&[0x88, payload.len() as u8]).unwrap();
            stream.write_all(&payload).unwrap();
        });
        let mut socket = Socket::connect(&address, "/").unwrap();
        assert_eq!(socket.read_text().unwrap_err().to_string(), expected);
        server.join().unwrap();
    }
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
    expect_native_origin(&mut reader, Some("http://localhost"));
    let mut writer = stream.try_clone().unwrap();
    writer
        .write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n")
        .unwrap();
    (stream, reader)
}

/// Check the exact header count too: omission is different from an empty origin.
fn expect_native_origin(reader: &mut impl BufRead, expected: Option<&str>) {
    let mut origins = Vec::new();
    loop {
        let mut line = String::new();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        if line.to_ascii_lowercase().starts_with("origin:") {
            origins.push(line);
        }
    }
    assert_eq!(
        origins,
        expected
            .into_iter()
            .map(|value| format!("Origin: {value}\r\n"))
            .collect::<Vec<_>>()
    );
}

/// One masked client frame, as text.
fn receive(reader: &mut impl Read) -> serde_json::Value {
    serde_json::from_str(&receive_text(reader)).unwrap()
}

fn receive_text(reader: &mut impl Read) -> String {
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
    String::from_utf8(payload).unwrap()
}

fn reply(mut stream: impl Write, message: &serde_json::Value) {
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

fn tls_config(protocol: &'static rustls::SupportedProtocolVersion) -> Arc<rustls::ServerConfig> {
    let certificate = rustls::pki_types::CertificateDer::from(
        include_bytes!("../tests/fixtures/ssap/localhost-cert.der").to_vec(),
    );
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(
        include_bytes!("../tests/fixtures/ssap/localhost-key.der").to_vec(),
    );
    Arc::new(
        rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_protocol_versions(&[protocol])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key.into())
        .unwrap(),
    )
}

fn accept_tls(
    listener: &TcpListener,
    config: Arc<rustls::ServerConfig>,
    origin: Option<&str>,
) -> BufReader<rustls::StreamOwned<rustls::ServerConnection, std::net::TcpStream>> {
    let (stream, _) = listener.accept().unwrap();
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(TIMEOUT)).unwrap();
    let mut reader = BufReader::new(rustls::StreamOwned::new(
        rustls::ServerConnection::new(config).unwrap(),
        stream,
    ));
    expect_native_origin(&mut reader, origin);
    reader
        .get_mut()
        .write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n")
        .unwrap();
    reader
}

#[test]
fn secure_remote_prompts_registers_and_controls_over_both_tls_versions() {
    for (protocol, origin) in [
        (&rustls::version::TLS13, Some("http://localhost")),
        (&rustls::version::TLS12, Some("http://localhost")),
        (&rustls::version::TLS12, Some("file://")),
        (&rustls::version::TLS13, None),
        (&rustls::version::TLS13, Some("null")),
    ] {
        let (listener, address, key) = fake_tv();
        let endpoints = Box::leak(Box::new([Endpoint {
            address,
            secure: true,
        }]));
        let config = tls_config(protocol);
        let tv = thread::spawn(move || {
            for attempt in [Some("http://localhost"), Some("file://"), None] {
                if attempt == origin {
                    break;
                }
                let mut rejected = accept_tls(&listener, config.clone(), attempt);
                assert_eq!(receive(&mut rejected)["type"], "register");
                rejected
                    .get_mut()
                    .write_all(b"\x88\x10\x03\xf0invalid origin")
                    .unwrap();
            }
            let mut control = accept_tls(&listener, config.clone(), origin);
            assert_eq!(receive(&mut control)["type"], "register");
            reply(
                control.get_mut(),
                &serde_json::json!({
                    "type": "response", "id": "register", "payload": { "pairingType": "PROMPT" }
                }),
            );
            reply(
                control.get_mut(),
                &serde_json::json!({
                    "type": "registered", "id": "register", "payload": { "client-key": "test-key" }
                }),
            );
            let request = receive(&mut control);
            assert!(
                request["uri"]
                    .as_str()
                    .unwrap()
                    .ends_with("getPointerInputSocket")
            );
            reply(
                control.get_mut(),
                &serde_json::json!({
                    "type": "response", "id": request["id"],
                    "payload": { "socketPath": "wss://203.0.113.1:3001/resources/pointer" }
                }),
            );
            // Despite the returned remote host, the pointer stays on this local TLS listener.
            let mut pointer = accept_tls(&listener, config, origin);
            assert_eq!(receive_text(&mut pointer), "type:button\nname:UP\n\n");
            let request = receive(&mut control);
            assert_eq!(request["uri"], "ssap://audio/getVolume");
            reply(
                control.get_mut(),
                &serde_json::json!({
                    "type": "response", "id": request["id"], "payload": { "volume": 20, "mute": true }
                }),
            );
            let request = receive(&mut control);
            reply(
                control.get_mut(),
                &serde_json::json!({
                    "type": "response", "id": request["id"], "payload": { "state": "Active" }
                }),
            );
        });
        let mut service = Service::with_endpoints(endpoints, key.clone(), true);
        service.set_enabled(true);
        assert_eq!(next_status(&service), Status::Confirm);
        assert_eq!(next_status(&service), Status::Ready);
        assert!(service.diagnostic().is_none());
        assert_eq!(std::fs::read_to_string(&key).unwrap(), "test-key");
        service.send(Command::Button("UP"), None);
        let (send, receive) = mpsc::channel();
        service.send(Command::Read(send), None);
        let reading = receive.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(reading.volume, 20);
        assert!(reading.muted);
        tv.join().unwrap();
        let _ = std::fs::remove_file(key);
    }
}

#[test]
fn unavailable_secure_port_falls_back_to_legacy_plain_remote() {
    let (listener, address, key) = fake_tv();
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_address = Box::leak(closed.local_addr().unwrap().to_string().into_boxed_str());
    drop(closed);
    let endpoints = Box::leak(Box::new([
        Endpoint {
            address: closed_address,
            secure: true,
        },
        Endpoint {
            address,
            secure: false,
        },
    ]));
    let tv = thread::spawn(move || {
        let (control, mut reader) = accept(&listener);
        assert_eq!(receive(&mut reader)["type"], "register");
        reply(
            &control,
            &serde_json::json!({
                "type": "registered", "id": "register", "payload": { "client-key": "legacy" }
            }),
        );
        let request = receive(&mut reader);
        reply(
            &control,
            &serde_json::json!({
                "type": "response", "id": request["id"], "payload": { "socketPath": "ws://tv:3000/pointer" }
            }),
        );
        let (_pointer, mut reader) = accept(&listener);
        assert_eq!(receive_text(&mut reader), "type:button\nname:HOME\n\n");
    });
    let mut service = Service::with_endpoints(endpoints, key.clone(), true);
    service.set_enabled(true);
    assert_eq!(next_status(&service), Status::Ready);
    service.send(Command::Button("HOME"), None);
    tv.join().unwrap();
    let _ = std::fs::remove_file(key);
}

#[test]
fn denied_secure_pairing_never_retries_on_the_plain_port() {
    let (listener, address, key) = fake_tv();
    let fallback = TcpListener::bind("127.0.0.1:0").unwrap();
    let plain = Box::leak(fallback.local_addr().unwrap().to_string().into_boxed_str());
    let endpoints = Box::leak(Box::new([
        Endpoint {
            address,
            secure: true,
        },
        Endpoint {
            address: plain,
            secure: false,
        },
    ]));
    let tv = thread::spawn(move || {
        let mut control = accept_tls(
            &listener,
            tls_config(&rustls::version::TLS13),
            Some("http://localhost"),
        );
        assert_eq!(receive(&mut control)["type"], "register");
        reply(
            control.get_mut(),
            &serde_json::json!({
                "type": "error", "id": "register", "error": "403 denied"
            }),
        );
    });
    let mut service = Service::with_endpoints(endpoints, key.clone(), true);
    service.set_enabled(true);
    assert_eq!(next_status(&service), Status::Denied);
    fallback.set_nonblocking(true).unwrap();
    assert!(fallback.accept().is_err());
    tv.join().unwrap();
    let _ = std::fs::remove_file(key);
}

#[test]
fn tv_transport_rejects_non_loopback_peers_before_connecting() {
    for secure in [true, false] {
        assert!(Transport::connect("192.0.2.1:3001".parse().unwrap(), secure, TIMEOUT).is_err());
    }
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
fn repeated_origin_rejection_is_bounded_and_reports_the_actual_attempts() {
    let (listener, address, key) = fake_tv();
    std::fs::write(&key, "saved-key").unwrap();
    let tv = thread::spawn(move || {
        for expected in [
            Some("http://localhost"),
            Some("file://"),
            None,
            Some("null"),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            expect_native_origin(&mut reader, expected);
            stream
                .write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n")
                .unwrap();
            assert_eq!(receive(&mut reader)["payload"]["client-key"], "saved-key");
            stream.write_all(b"\x88\x10\x03\xf0invalid origin").unwrap();
        }
        listener
    });
    let mut service = Service::at(address, key.clone(), true);
    service.set_enabled(true);
    assert_eq!(next_status(&service), Status::Unavailable);
    let detail = service.diagnostic().unwrap();
    assert!(detail.starts_with(&format!("ws://{address}: ")));
    for origin in ["http://localhost", "file://", "omitted", "null"] {
        assert!(detail.contains(&format!("Origin {origin}: registration read: Remote interface closed (code 1008: invalid origin)")));
    }
    assert!(!detail.contains("saved-key"));
    assert_eq!(std::fs::read_to_string(&key).unwrap(), "saved-key");
    let _ = std::fs::remove_file(key);
    let listener = tv.join().unwrap();
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn failed_fallback_upgrade_keeps_the_first_origin_rejection() {
    let (listener, address, key) = fake_tv();
    let tv = thread::spawn(move || {
        let (mut stream, mut reader) = accept(&listener);
        assert_eq!(receive(&mut reader)["type"], "register");
        stream.write_all(b"\x88\x10\x03\xf0invalid origin").unwrap();
        let (mut fallback, _) = listener.accept().unwrap();
        expect_native_origin(
            &mut BufReader::new(fallback.try_clone().unwrap()),
            Some("file://"),
        );
        fallback
            .write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n")
            .unwrap();
    });
    let mut service = Service::at(address, key, true);
    service.set_enabled(true);
    assert_eq!(next_status(&service), Status::Unavailable);
    let detail = service.diagnostic().unwrap();
    assert!(detail.contains("Origin http://localhost: registration read:"));
    assert!(detail.contains("1008: invalid origin"));
    assert!(detail.contains("Origin file://: connect/upgrade:"));
    assert!(!detail.contains("Origin omitted"));
    tv.join().unwrap();
}

#[test]
fn origin_close_after_prompt_does_not_repeat_registration() {
    let (listener, address, key) = fake_tv();
    let tv = thread::spawn(move || {
        let (mut stream, mut reader) = accept(&listener);
        assert_eq!(receive(&mut reader)["type"], "register");
        reply(
            &stream,
            &serde_json::json!({"type":"response","payload":{"pairingType":"PROMPT"}}),
        );
        stream.write_all(b"\x88\x10\x03\xf0invalid origin").unwrap();
        listener
    });
    let mut service = Service::at(address, key, true);
    service.set_enabled(true);
    assert_eq!(next_status(&service), Status::Confirm);
    assert_eq!(next_status(&service), Status::Unavailable);
    let listener = tv.join().unwrap();
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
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
