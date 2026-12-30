//! Off-SDL local Jellyfin server discovery: UDP broadcast on Jellyfin's
//! 7359 discovery port, with a bounded local /24 TCP fallback on 8096.
use super::{
    ErrorKind, Result,
    client::{Client, ServerInfo, normalize_server_url},
    err,
};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket},
    sync::Mutex,
    time::{Duration, Instant},
};

const DISCOVERY_PORT: u16 = 7359;
const DEFAULT_HTTP_PORT: u16 = 8096;
const DISCOVERY_QUERY: &[u8] = b"who is JellyfinServer?";
const UDP_WINDOW: Duration = Duration::from_millis(2400);
const UDP_READ_TIMEOUT: Duration = Duration::from_millis(220);
const SCAN_TIMEOUT: Duration = Duration::from_millis(90);
const MAX_RESULTS: usize = 5;
const DISCOVERY_BUDGET: Duration = Duration::from_secs(6);
const SAVED_VALIDATE: Duration = Duration::from_millis(2500);
const CANDIDATE_VALIDATE: Duration = Duration::from_millis(1500);

#[derive(Debug, PartialEq, Eq)]
struct Answer {
    address: String,
    sender: IpAddr,
}

/// Discovers reachable Jellyfin servers without touching credentials.
/// Loopback test origins never probe the real network: a saved test URL is
/// validated through the loopback server and returned as-is.
pub(crate) fn discover_servers(
    client: &Client,
    saved_url: &str,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<ServerInfo>> {
    if cancelled() {
        return Err(err(ErrorKind::Cancelled));
    }
    let deadline = Instant::now() + DISCOVERY_BUDGET;
    if client.test_origin().is_some() {
        if saved_url.trim().is_empty() {
            return Ok(Vec::new());
        }
        let server = normalize_server_url(saved_url).map_err(|_| err(ErrorKind::Unreachable))?;
        let remaining = remaining(deadline).ok_or_else(|| err(ErrorKind::Timeout))?;
        return client
            .validate_server_with_timeout(&server, remaining.min(SAVED_VALIDATE))
            .map(|info| vec![info]);
    }
    // Desktop previews/tests never probe LAN sockets; TV builds (webos feature)
    // perform real discovery, while desktop tests exercise pure helpers.
    if !cfg!(feature = "webos") {
        return Ok(Vec::new());
    }
    if !saved_url.trim().is_empty()
        && let Ok(server) = normalize_server_url(saved_url)
    {
        let result = validate_bounded(client, &server, deadline, SAVED_VALIDATE, cancelled)?;
        if let Ok(info) = result {
            return Ok(vec![info]);
        }
    }
    let (answers, udp_error) = udp_answers(cancelled);
    if cancelled() {
        return Err(err(ErrorKind::Cancelled));
    }
    let had_answers = !answers.is_empty();
    let mut found = Vec::new();
    for answer in answers {
        let Ok(server) = normalize_server_url(&answer.address) else {
            continue;
        };
        for candidate in host_corrected(&server, answer.sender)
            .into_iter()
            .chain(std::iter::once(server))
        {
            if let Ok(info) =
                validate_bounded(client, &candidate, deadline, CANDIDATE_VALIDATE, cancelled)?
            {
                push_unique(&mut found, info);
                break;
            }
        }
        if found.len() >= MAX_RESULTS {
            return Ok(found);
        }
        if remaining(deadline).is_none() {
            break;
        }
    }
    let local = local_ipv4();
    if found.is_empty()
        && let Some(local) = local
    {
        let reachable = scan_subnet(local, cancelled, deadline, &|address| {
            let socket = SocketAddr::new(IpAddr::V4(address), DEFAULT_HTTP_PORT);
            TcpStream::connect_timeout(&socket, SCAN_TIMEOUT).is_ok()
        })?;
        for address in reachable {
            let Ok(server) = normalize_server_url(&address.to_string()) else {
                continue;
            };
            if let Ok(info) =
                validate_bounded(client, &server, deadline, CANDIDATE_VALIDATE, cancelled)?
            {
                push_unique(&mut found, info);
                if found.len() >= MAX_RESULTS {
                    return Ok(found);
                }
            }
            if remaining(deadline).is_none() {
                break;
            }
        }
    }
    if found.is_empty() && (had_answers || udp_error || local.is_none()) {
        return Err(err(ErrorKind::Unreachable));
    }
    Ok(found)
}

fn remaining(deadline: Instant) -> Option<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
}

fn validate_bounded(
    client: &Client,
    server: &super::client::NormalizedServerUrl,
    deadline: Instant,
    cap: Duration,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Result<ServerInfo>> {
    if cancelled() {
        return Err(err(ErrorKind::Cancelled));
    }
    let left = remaining(deadline).ok_or_else(|| err(ErrorKind::Timeout))?;
    let result = client.validate_server_with_timeout(server, left.min(cap));
    if cancelled() {
        return Err(err(ErrorKind::Cancelled));
    }
    Ok(result)
}

fn push_unique(found: &mut Vec<ServerInfo>, info: ServerInfo) {
    if found.len() >= MAX_RESULTS {
        return;
    }
    if !found
        .iter()
        .any(|existing| existing.server_url == info.server_url)
    {
        found.push(info);
    }
}

fn parse_answer(packet: &[u8], sender: IpAddr, answers: &[Answer]) -> Option<Answer> {
    let value = serde_json::from_slice::<serde_json::Value>(packet).ok()?;
    let address = value.get("Address")?.as_str()?;
    if address.is_empty() || answers.iter().any(|answer| answer.address == address) {
        return None;
    }
    Some(Answer {
        address: address.to_owned(),
        sender,
    })
}

fn udp_answers(cancelled: &(dyn Fn() -> bool + Sync)) -> (Vec<Answer>, bool) {
    let mut network_error = false;
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else {
        return (Vec::new(), true);
    };
    if socket.set_broadcast(true).is_err() {
        network_error = true;
    }
    if socket.set_read_timeout(Some(UDP_READ_TIMEOUT)).is_err() {
        return (Vec::new(), true);
    }
    let local = local_ipv4();
    let mut targets = vec![SocketAddr::new(
        IpAddr::V4(Ipv4Addr::BROADCAST),
        DISCOVERY_PORT,
    )];
    if let Some(local) = local {
        let octets = local.octets();
        targets.push(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(octets[0], octets[1], octets[2], 255)),
            DISCOVERY_PORT,
        ));
    }
    let started = Instant::now();
    let mut next_send = Instant::now();
    let mut sends = 0;
    let mut answers: Vec<Answer> = Vec::new();
    let mut buffer = [0u8; 2048];
    let mut last_answer: Option<Instant> = None;
    while started.elapsed() < UDP_WINDOW {
        if last_answer.is_some_and(|at| at.elapsed() >= Duration::from_millis(250)) {
            break;
        }
        if cancelled() {
            break;
        }
        if sends < 3 && Instant::now() >= next_send {
            let mut sent = false;
            for target in &targets {
                match socket.send_to(DISCOVERY_QUERY, target) {
                    Ok(_) => sent = true,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => network_error = true,
                }
            }
            if !sent {
                network_error = true;
            }
            sends += 1;
            next_send = Instant::now() + Duration::from_millis(350);
        }
        match socket.recv_from(&mut buffer) {
            Ok((length, source)) => {
                if let Some(answer) = parse_answer(&buffer[..length], source.ip(), &answers) {
                    answers.push(answer);
                    last_answer = Some(Instant::now());
                    if answers.len() >= MAX_RESULTS {
                        break;
                    }
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) => {}
            Err(_) => {
                network_error = true;
                break;
            }
        }
    }
    (answers, network_error)
}

fn scan_subnet(
    local: Ipv4Addr,
    cancelled: &(dyn Fn() -> bool + Sync),
    deadline: Instant,
    probe: &(dyn Fn(Ipv4Addr) -> bool + Sync),
) -> Result<Vec<Ipv4Addr>> {
    let hosts: Vec<Ipv4Addr> = subnet_hosts(local).collect();
    let mut reachable = Vec::new();
    for chunk in hosts.chunks(16) {
        if cancelled() {
            return Err(err(ErrorKind::Cancelled));
        }
        if remaining(deadline).is_none() {
            break;
        }
        let batch = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for &address in chunk {
                let batch = &batch;
                scope.spawn(move || {
                    if probe(address) {
                        super::lock(batch).push(address);
                    }
                });
            }
        });
        let mut batch = batch
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        batch.sort();
        reachable.extend(batch);
    }
    Ok(reachable)
}

fn host_corrected(
    server: &super::client::NormalizedServerUrl,
    sender: IpAddr,
) -> Option<super::client::NormalizedServerUrl> {
    if sender.is_unspecified() || sender.to_string() == server.host {
        return None;
    }
    let host = if sender.is_ipv6() {
        format!("[{sender}]")
    } else {
        sender.to_string()
    };
    let port = server.port.unwrap_or(if server.scheme == "https" {
        8920
    } else {
        DEFAULT_HTTP_PORT
    });
    normalize_server_url(&format!(
        "{}://{host}:{port}{}",
        server.scheme, server.base_path
    ))
    .ok()
}

fn local_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

fn subnet_hosts(local: Ipv4Addr) -> impl Iterator<Item = Ipv4Addr> {
    let octets = local.octets();
    (1..=254)
        .filter(move |last| *last != octets[3])
        .map(move |last| Ipv4Addr::new(octets[0], octets[1], octets[2], last))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv6Addr;

    fn answer(address: &str, sender: &str) -> Answer {
        Answer {
            address: address.into(),
            sender: sender.parse().unwrap(),
        }
    }

    #[test]
    fn udp_answer_parsing_dedups_and_ignores_invalid_packets() {
        let sender: IpAddr = "192.168.1.9".parse().unwrap();
        assert_eq!(
            parse_answer(br#"{"Address":"http://10.0.0.2:8096"}"#, sender, &[]),
            Some(Answer {
                address: "http://10.0.0.2:8096".into(),
                sender,
            })
        );
        assert!(parse_answer(b"not json", sender, &[]).is_none());
        assert!(parse_answer(br#"{"Name":"no address"}"#, sender, &[]).is_none());
        assert!(parse_answer(br#"{"Address":""}"#, sender, &[]).is_none());
        let existing = vec![answer("http://10.0.0.2:8096", "192.168.1.9")];
        assert!(
            parse_answer(br#"{"Address":"http://10.0.0.2:8096"}"#, sender, &existing).is_none()
        );
    }

    #[test]
    fn host_correction_uses_the_sender_address_for_container_answers() {
        let advertised = normalize_server_url("http://10.0.0.2:8096/jellyfin").unwrap();
        let corrected = host_corrected(&advertised, "192.168.1.40".parse().unwrap()).unwrap();
        assert_eq!(corrected.url, "http://192.168.1.40:8096/jellyfin");
        assert!(host_corrected(&advertised, "10.0.0.2".parse().unwrap()).is_none());
        assert!(host_corrected(&advertised, IpAddr::V4(Ipv4Addr::UNSPECIFIED)).is_none());
        let v6 = host_corrected(&advertised, IpAddr::V6(Ipv6Addr::LOCALHOST)).unwrap();
        assert_eq!(v6.url, "http://[::1]:8096/jellyfin");
    }

    #[test]
    fn unique_servers_are_deduped_and_capped() {
        let info = |index: usize| ServerInfo {
            server_url: format!("http://host{index}:8096"),
            server_id: format!("id{index}"),
            server_name: format!("Host {index}"),
            version: "10.9.0".into(),
            product_name: "Jellyfin Server".into(),
            used_http_default: true,
            needs_http_consent: true,
        };
        let mut found = Vec::new();
        push_unique(&mut found, info(0));
        push_unique(&mut found, info(0));
        assert_eq!(found.len(), 1);
        for index in 1..10 {
            push_unique(&mut found, info(index));
        }
        assert_eq!(found.len(), MAX_RESULTS);
    }

    #[test]
    fn subnet_scan_is_injectable_and_stops_on_cancellation_between_batches() {
        let local: Ipv4Addr = [192, 168, 1, 10].into();
        let probed = Mutex::new(Vec::new());
        let reachable = scan_subnet(
            local,
            &|| false,
            Instant::now() + Duration::from_secs(60),
            &|address| {
                probed.lock().unwrap().push(address);
                address.octets()[3] == 42 || address.octets()[3] == 250
            },
        )
        .unwrap();
        assert_eq!(
            reachable,
            vec![
                Ipv4Addr::new(192, 168, 1, 42),
                Ipv4Addr::new(192, 168, 1, 250)
            ]
        );
        assert_eq!(probed.lock().unwrap().len(), 253);

        let calls = Mutex::new(0usize);
        let cancelled = || *calls.lock().unwrap() >= 16;
        let partial = scan_subnet(
            local,
            &cancelled,
            Instant::now() + Duration::from_secs(60),
            &|_| {
                *calls.lock().unwrap() += 1;
                true
            },
        );
        assert_eq!(partial.unwrap_err().kind(), ErrorKind::Cancelled);
        assert_eq!(*calls.lock().unwrap(), 16);
    }
}
