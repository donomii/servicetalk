//! Original bounded HTTP/1.x JSON POST/GET client and origin-form path decoder.
//! Socket I/O uses std::net. Behavioral references:
//! RFC 9110 / RFC 9112. No third-party implementation is embedded or invoked.

use std::fmt;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

pub mod server;

pub const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_HEADER_BYTES: usize = 16 * 1024;

/// Decoded path used by the Smalltalk request object, without its leading slash
/// or query. This is an origin-form subset, not a general URL parser. Dot
/// segments are rejected explicitly until URL normalization is implemented.
pub fn request_path(target: &str) -> Result<String, Error> {
    if target.len() > 8192
        || !target.starts_with('/')
        || target.contains('#')
        || target.bytes().any(|byte| !(33..=126).contains(&byte))
    {
        return Err(error("Expected bounded ASCII origin-form request target"));
    }
    let (path, _) = target.split_once('?').unwrap_or((target, ""));
    let bytes = &path.as_bytes()[1..];
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%' {
            let digits = bytes
                .get(index + 1..index + 3)
                .ok_or_else(|| error("Incomplete request path escape"))?;
            let high = (digits[0] as char)
                .to_digit(16)
                .ok_or_else(|| error("Invalid request path escape"))?;
            let low = (digits[1] as char)
                .to_digit(16)
                .ok_or_else(|| error("Invalid request path escape"))?;
            decoded.push((high * 16 + low) as u8);
            index += 3;
        } else {
            decoded.push(byte);
            index += 1;
        }
    }
    let path = String::from_utf8(decoded).map_err(|_| error("Request path is not UTF-8"))?;
    if path.chars().any(char::is_control) || path.split('/').any(|p| p == "." || p == "..") {
        return Err(error(
            "Request path controls and dot segments are unsupported",
        ));
    }
    Ok(path)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self(format!("HTTP I/O: {error}"))
    }
}
fn error(message: &str) -> Error {
    Error(message.into())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url {
    pub address: SocketAddr,
    pub authority: String,
    pub target: String,
}

impl Url {
    pub fn parse(source: &str) -> Result<Self, Error> {
        if source.len() > 8192
            || !source
                .get(..7)
                .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
        {
            return Err(error("Expected bounded http:// URL"));
        }
        if source.bytes().any(|b| !(33..=126).contains(&b)) || source.contains('#') {
            return Err(error(
                "URL must use ASCII URI encoding without controls, spaces or fragments",
            ));
        }
        let rest = &source[7..];
        let split = rest.find(['/', '?']).unwrap_or(rest.len());
        let authority = &rest[..split];
        if authority.is_empty() || authority.contains('@') {
            return Err(error("Invalid HTTP authority"));
        }
        let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
            let end = rest.find(']').ok_or_else(|| error("Unclosed IPv6 host"))?;
            (&rest[..end], &rest[end + 1..])
        } else {
            match authority.split_once(':') {
                Some((host, _)) => (host, &authority[host.len()..]),
                None => (authority, ""),
            }
        };
        let port = if port.is_empty() {
            80
        } else {
            let digits = port
                .strip_prefix(':')
                .ok_or_else(|| error("Invalid port"))?;
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err(error("Invalid port"));
            }
            let port: u16 = digits.parse().map_err(|_| error("Invalid port"))?;
            if port == 0 {
                return Err(error("Port must be nonzero"));
            }
            port
        };
        let ip = if host.eq_ignore_ascii_case("localhost") {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        } else {
            host.parse::<IpAddr>().map_err(|_| {
                error("Only numeric IP hosts and localhost are supported; DNS is pending")
            })?
        };
        if matches!(ip, IpAddr::V6(_)) && !authority.starts_with('[') {
            return Err(error("IPv6 hosts require brackets"));
        }
        if authority.starts_with('[') && !matches!(ip, IpAddr::V6(_)) {
            return Err(error("Brackets require an IPv6 host"));
        }
        let path = &rest[split..];
        let target = if path.is_empty() {
            "/".into()
        } else if path.starts_with('?') {
            format!("/{path}")
        } else {
            path.into()
        };
        Ok(Self {
            address: SocketAddr::new(ip, port),
            authority: authority.into(),
            target,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

struct Connection {
    stream: TcpStream,
    deadline: Instant,
    buffer: Vec<u8>,
    offset: usize,
}

impl Connection {
    fn remaining(&self) -> Result<Duration, Error> {
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| error("HTTP deadline exceeded"))
    }

    fn write(&mut self, mut bytes: &[u8]) -> Result<(), Error> {
        while !bytes.is_empty() {
            self.stream.set_write_timeout(Some(self.remaining()?))?;
            let count = self.stream.write(bytes)?;
            if count == 0 {
                return Err(error("HTTP connection closed during write"));
            }
            bytes = &bytes[count..];
        }
        Ok(())
    }

    fn fill(&mut self) -> Result<bool, Error> {
        let remaining = self.remaining()?;
        if self.offset < self.buffer.len() {
            return Ok(true);
        }
        self.stream.set_read_timeout(Some(remaining))?;
        self.buffer.resize(8192, 0);
        let count = self.stream.read(&mut self.buffer)?;
        self.buffer.truncate(count);
        self.offset = 0;
        Ok(count != 0)
    }

    fn line(&mut self, budget: &mut usize) -> Result<String, Error> {
        let mut bytes = Vec::new();
        loop {
            if !self.fill()? {
                return Err(error("Incomplete HTTP line"));
            }
            if *budget == 0 {
                return Err(error("HTTP header/line limit exceeded"));
            }
            *budget -= 1;
            let byte = self.buffer[self.offset];
            self.offset += 1;
            if byte == b'\n' {
                if bytes.pop() != Some(b'\r') {
                    return Err(error("HTTP lines require CRLF"));
                }
                return String::from_utf8(bytes).map_err(|_| error("Invalid HTTP header text"));
            }
            bytes.push(byte);
        }
    }

    fn exact(&mut self, length: usize) -> Result<Vec<u8>, Error> {
        if length > MAX_BODY_BYTES {
            return Err(error("HTTP body limit exceeded"));
        }
        let mut bytes = Vec::with_capacity(length);
        while bytes.len() < length {
            if !self.fill()? {
                return Err(error("Incomplete HTTP body"));
            }
            let count = (length - bytes.len()).min(self.buffer.len() - self.offset);
            bytes.extend_from_slice(&self.buffer[self.offset..self.offset + count]);
            self.offset += count;
        }
        Ok(bytes)
    }

    fn until_close(&mut self) -> Result<Vec<u8>, Error> {
        let mut bytes = Vec::new();
        while self.fill()? {
            let rest = &self.buffer[self.offset..];
            if rest.len() > MAX_BODY_BYTES - bytes.len() {
                return Err(error("HTTP body limit exceeded"));
            }
            bytes.extend_from_slice(rest);
            self.offset = self.buffer.len();
        }
        Ok(bytes)
    }

    fn chunked(&mut self, headers: &mut usize) -> Result<Vec<u8>, Error> {
        let mut bytes = Vec::new();
        for _ in 0..100_000 {
            let mut line_budget = MAX_HEADER_BYTES;
            let line = self.line(&mut line_budget)?;
            if !line.bytes().all(|b| b == b'\t' || (32..=126).contains(&b)) {
                return Err(error("Invalid HTTP chunk line"));
            }
            // RFC 9112 section 7.1.1 permits SP/HTAB before an extension's
            // semicolon, but not before a bare chunk size or its CRLF.
            let size = match line.split_once(';') {
                Some((size, _)) => size.trim_end_matches([' ', '\t']),
                None => line.as_str(),
            };
            if size.is_empty() || !size.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(error("Invalid HTTP chunk size"));
            }
            let size =
                usize::from_str_radix(size, 16).map_err(|_| error("HTTP chunk size overflow"))?;
            if size == 0 {
                loop {
                    let trailer = self.line(headers)?;
                    if trailer.is_empty() {
                        return Ok(bytes);
                    }
                    let (name, _) = field(&trailer)?;
                    if name.eq_ignore_ascii_case("content-length")
                        || name.eq_ignore_ascii_case("transfer-encoding")
                    {
                        return Err(error("Framing fields are forbidden in HTTP trailers"));
                    }
                }
            }
            if size > MAX_BODY_BYTES - bytes.len() {
                return Err(error("HTTP body limit exceeded"));
            }
            bytes.extend(self.exact(size)?);
            if self.exact(2)? != b"\r\n" {
                return Err(error("Missing HTTP chunk terminator"));
            }
        }
        Err(error("HTTP chunk count limit exceeded"))
    }
}

fn field(line: &str) -> Result<(&str, &str), Error> {
    let (name, value) = line
        .split_once(':')
        .ok_or_else(|| error("Invalid HTTP header"))?;
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
        || !value.bytes().all(|b| b == b'\t' || (32..=126).contains(&b))
    {
        return Err(error("Invalid HTTP header"));
    }
    Ok((name, value.trim_matches([' ', '\t'])))
}

/// One JSON POST, one connection, no retries, redirects, TLS or subprocesses.
/// The deadline covers connect/write/read; numeric hosts avoid unbounded DNS.
pub fn post(url: &str, body: &[u8], timeout: Duration) -> Result<Response, Error> {
    request(url, body, timeout, false)
}

/// One bounded GET using the same response framing/deadline rules as POST.
pub fn get(url: &str, timeout: Duration) -> Result<Response, Error> {
    request(url, &[], timeout, true)
}

fn request(url: &str, body: &[u8], timeout: Duration, get: bool) -> Result<Response, Error> {
    let url = Url::parse(url)?;
    if body.len() > MAX_BODY_BYTES {
        return Err(error("HTTP request body limit exceeded"));
    }
    if timeout.is_zero() {
        return Err(error("HTTP timeout must be positive"));
    }
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| error("HTTP timeout overflow"))?;
    let stream = TcpStream::connect_timeout(&url.address, timeout)?;
    let mut connection = Connection {
        stream,
        deadline,
        buffer: Vec::new(),
        offset: 0,
    };
    let method = if get { "GET" } else { "POST" };
    let headers = format!("{method} {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", url.target, url.authority, body.len());
    connection.write(headers.as_bytes())?;
    connection.write(body)?;
    let mut header_budget = MAX_HEADER_BYTES;
    for _ in 0..6 {
        let status = connection.line(&mut header_budget)?;
        if !status
            .bytes()
            .all(|b| b == b'\t' || (32..=126).contains(&b))
        {
            return Err(error("Invalid HTTP status"));
        }
        let mut pieces = status.splitn(3, ' ');
        let version = pieces.next();
        if !matches!(version, Some("HTTP/1.1" | "HTTP/1.0")) {
            return Err(error("Unsupported HTTP response version"));
        }
        let digits = pieces.next().unwrap_or("");
        if pieces.next().is_none() {
            return Err(error("Incomplete HTTP status line"));
        }
        if digits.len() != 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(error("Invalid HTTP status"));
        }
        let status: u16 = digits.parse().map_err(|_| error("Invalid HTTP status"))?;
        if !(100..=599).contains(&status) || status == 101 {
            return Err(error("Unsupported HTTP status/upgrade"));
        }
        let mut length = None;
        let mut chunked = false;
        loop {
            let line = connection.line(&mut header_budget)?;
            if line.is_empty() {
                break;
            }
            let (name, value) = field(&line)?;
            if name.eq_ignore_ascii_case("content-length") {
                if length.is_some()
                    || value.is_empty()
                    || !value.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(error("Invalid or duplicate Content-Length"));
                }
                length = Some(
                    value
                        .parse::<usize>()
                        .map_err(|_| error("Content-Length overflow"))?,
                );
            } else if name.eq_ignore_ascii_case("transfer-encoding") {
                if version == Some("HTTP/1.0") {
                    return Err(error("Transfer-Encoding requires HTTP/1.1"));
                }
                if chunked || !value.eq_ignore_ascii_case("chunked") {
                    return Err(error("Unsupported Transfer-Encoding"));
                }
                chunked = true;
            } else if name.eq_ignore_ascii_case("content-encoding")
                && !value.eq_ignore_ascii_case("identity")
            {
                return Err(error("Content-Encoding is unsupported"));
            }
        }
        if length.is_some() && chunked {
            return Err(error("Ambiguous HTTP body framing"));
        }
        if status < 200 {
            continue;
        }
        let body = if status == 204 || status == 304 {
            Vec::new()
        } else if chunked {
            connection.chunked(&mut header_budget)?
        } else if let Some(length) = length {
            connection.exact(length)?
        } else {
            connection.until_close()?
        };
        return Ok(Response { status, body });
    }
    Err(error("Too many informational HTTP responses"))
}
