//! The health probe: how the supervisor tells a working server from a hung one.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};

use super::PROBE_TIMEOUT;

/// The result of one `GET /api/remote/health`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Healthy,
    /// Nothing listening.
    Refused,
    /// Something listening that didn't answer 200 in time.
    Unhealthy,
}

/// Probes `http://127.0.0.1:<port>/api/remote/health`: only HTTP 200 is healthy.
pub fn probe_health(port: u16) -> Health {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = match TcpStream::connect_timeout(&addr, PROBE_TIMEOUT) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => return Health::Refused,
        Err(_) => return Health::Unhealthy,
    };
    let _ = stream.set_read_timeout(Some(PROBE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(PROBE_TIMEOUT));
    let request = format!(
        "GET /api/remote/health HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(request.as_bytes()).is_err() {
        return Health::Unhealthy;
    }
    let mut head = [0u8; 16];
    let mut got = 0;
    while got < head.len() {
        match stream.read(&mut head[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    let line = String::from_utf8_lossy(&head[..got]);
    if line.starts_with("HTTP/1.") && line.get(9..12) == Some("200") {
        Health::Healthy
    } else {
        Health::Unhealthy
    }
}
