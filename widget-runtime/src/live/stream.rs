//! A plain or TLS connection to the approved server, with the same address rules as HTTP.
use super::Failure;
use crate::feed::public;
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs},
    sync::Arc,
    time::Duration,
};
use ureq::http::Uri;

const CONNECT: Duration = Duration::from_secs(5);
/// How long a quiet connection waits before it looks for something to send.
const POLL: Duration = Duration::from_millis(100);

pub(super) enum Stream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

/// Check the addresses that are connected to, not a separate lookup.
fn addresses(host: &str, port: u16, lan: bool) -> Option<Vec<SocketAddr>> {
    let found: Vec<_> = (host, port)
        .to_socket_addrs()
        .ok()?
        .filter(SocketAddr::is_ipv4)
        .collect();
    let allowed = found.iter().all(|address| match address.ip() {
        IpAddr::V4(ip) if lan => ip.is_private() && ip.to_string() == host,
        IpAddr::V4(ip) => public(ip),
        IpAddr::V6(_) => false,
    });
    (allowed && !found.is_empty()).then_some(found)
}

impl Stream {
    pub(super) fn connect(server: &Uri, lan: bool) -> Result<Self, Failure> {
        let host = server.host().ok_or(Failure::Offline)?;
        let secure = server.scheme_str() == Some("https");
        let port = server.port_u16().unwrap_or(if secure { 443 } else { 80 });
        let stream = addresses(host, port, lan)
            .and_then(|found| {
                found
                    .iter()
                    .take(2)
                    .find_map(|address| TcpStream::connect_timeout(address, CONNECT).ok())
            })
            .ok_or(Failure::Offline)?;
        let offline = |_| Failure::Offline;
        stream.set_read_timeout(Some(CONNECT)).map_err(offline)?;
        let stream = if secure {
            Self::secure(host, stream)?
        } else {
            Self::Plain(stream)
        };
        stream.prepare().map_err(offline)?;
        Ok(stream)
    }

    fn secure(host: &str, stream: TcpStream) -> Result<Self, Failure> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|_| Failure::Offline)?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = rustls::pki_types::ServerName::try_from(host.to_owned())
            .map_err(|_| Failure::Offline)?;
        let connection =
            rustls::ClientConnection::new(Arc::new(config), name).map_err(|_| Failure::Offline)?;
        let mut tls = rustls::StreamOwned::new(connection, stream);
        while tls.conn.is_handshaking() {
            tls.conn
                .complete_io(&mut tls.sock)
                .map_err(|_| Failure::Offline)?;
        }
        Ok(Self::Tls(Box::new(tls)))
    }

    pub(super) fn prepare(&self) -> io::Result<()> {
        let tcp = match self {
            Self::Plain(stream) => stream,
            Self::Tls(stream) => &stream.sock,
        };
        tcp.set_nodelay(true)?;
        tcp.set_write_timeout(Some(CONNECT))?;
        tcp.set_read_timeout(Some(POLL))
    }

    /// Append what has arrived. `false` if nothing did within a moment.
    pub(super) fn fill(&mut self, buffer: &mut Vec<u8>) -> Result<bool, Failure> {
        let mut chunk = [0; 4096];
        let read = match self {
            Self::Plain(stream) => stream.read(&mut chunk),
            Self::Tls(stream) => stream.read(&mut chunk),
        };
        match read {
            Ok(0) => Err(Failure::Offline),
            Ok(count) => {
                buffer.extend_from_slice(&chunk[..count]);
                Ok(true)
            }
            Err(error) => match error.kind() {
                ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted => Ok(false),
                _ => Err(Failure::Offline),
            },
        }
    }

    pub(super) fn send(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        match self {
            Self::Plain(stream) => stream.write_all(bytes),
            Self::Tls(stream) => stream.write_all(bytes).and_then(|()| stream.flush()),
        }
        .map_err(|_| Failure::Offline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_approved_kind_of_address_is_connected_to() {
        assert!(addresses("192.168.1.20", 80, true).is_some());
        assert!(addresses("1.1.1.1", 443, false).is_some());
        for (host, lan) in [
            ("192.168.1.20", false),
            ("127.0.0.1", true),
            ("127.0.0.1", false),
            ("localhost", true),
            ("localhost", false),
            ("169.254.1.1", true),
            ("1.1.1.1", true),
            ("::1", false),
        ] {
            assert!(addresses(host, 80, lan).is_none(), "{host} {lan}");
        }
    }
}
