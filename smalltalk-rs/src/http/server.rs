//! Original bounded, one-request-per-connection HTTP listener. RFC 9110/9112
//! supply behavioral requirements; no third-party server code is embedded.

use super::*;
use std::net::{Shutdown, TcpListener};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread;

pub struct Listener {
    socket: Mutex<Option<TcpListener>>,
    stopped: AtomicBool,
    active: AtomicUsize,
    maximum: usize,
    connections: Mutex<Vec<Weak<ServerConnection>>>,
}

impl Listener {
    pub fn bind(port: u16, maximum: usize) -> Result<Arc<Self>, Error> {
        if maximum == 0 || maximum > 64 {
            return Err(error("Connection limit must be 1..64"));
        }
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        socket.set_nonblocking(true)?;
        Ok(Arc::new(Self {
            socket: Mutex::new(Some(socket)),
            stopped: AtomicBool::new(false),
            active: AtomicUsize::new(0),
            maximum,
            connections: Mutex::new(Vec::new()),
        }))
    }

    pub fn port(&self) -> Result<u16, Error> {
        self.socket
            .lock()
            .unwrap()
            .as_ref()
            .ok_or_else(|| error("Listener is closed"))?
            .local_addr()
            .map(|address| address.port())
            .map_err(Error::from)
    }

    pub fn accept(self: &Arc<Self>) -> Result<Option<Arc<ServerConnection>>, Error> {
        let socket = {
            let guard = self.socket.lock().unwrap();
            let Some(socket) = guard.as_ref() else {
                return Ok(None);
            };
            socket.try_clone()?
        };
        while !self.stopped.load(Ordering::Acquire) {
            match socket.accept() {
                Ok((stream, _)) => {
                    if self
                        .active
                        .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                            (count < self.maximum).then_some(count + 1)
                        })
                        .is_err()
                    {
                        let _ = stream.shutdown(Shutdown::Both);
                        continue;
                    }
                    let connection = Arc::new(ServerConnection {
                        stream: Mutex::new(Some(stream)),
                        accepted: Instant::now(),
                        closed: AtomicBool::new(false),
                        read: AtomicBool::new(false),
                        written: AtomicBool::new(false),
                        head: AtomicBool::new(false),
                        listener: Arc::downgrade(self),
                    });
                    {
                        let mut connections = self.connections.lock().unwrap();
                        connections.retain(|weak| {
                            weak.upgrade().is_some_and(|connection| {
                                !connection.closed.load(Ordering::Acquire)
                            })
                        });
                        connections.push(Arc::downgrade(&connection));
                    }
                    if self.stopped.load(Ordering::Acquire) {
                        connection.close();
                        return Ok(None);
                    }
                    return Ok(Some(connection));
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(cause) => {
                    if self.stopped.load(Ordering::Acquire) {
                        return Ok(None);
                    }
                    return Err(cause.into());
                }
            }
        }
        Ok(None)
    }

    pub fn close(&self) {
        self.stopped.store(true, Ordering::Release);
        self.socket.lock().unwrap().take();
        let connections: Vec<_> = self
            .connections
            .lock()
            .unwrap()
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        for connection in connections {
            connection.close();
        }
    }
}

pub struct ServerConnection {
    stream: Mutex<Option<TcpStream>>,
    accepted: Instant,
    closed: AtomicBool,
    read: AtomicBool,
    written: AtomicBool,
    head: AtomicBool,
    listener: Weak<Listener>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub target: String,
    pub body: Option<String>,
}

#[derive(Debug)]
pub struct RequestError {
    pub status: u16,
    pub message: &'static str,
}
impl RequestError {
    fn new(status: u16, message: &'static str) -> Self {
        Self { status, message }
    }
}

impl ServerConnection {
    fn socket(&self) -> Result<TcpStream, Error> {
        self.stream
            .lock()
            .unwrap()
            .as_ref()
            .ok_or_else(|| error("Connection closed"))?
            .try_clone()
            .map_err(Error::from)
    }
    pub fn read_request(&self, timeout: Duration) -> Result<Request, RequestError> {
        if self.read.swap(true, Ordering::AcqRel) {
            return Err(RequestError::new(400, "Request already read"));
        }
        let deadline = self
            .accepted
            .checked_add(timeout)
            .ok_or_else(|| RequestError::new(400, "Invalid timeout"))?;
        let stream = self
            .socket()
            .map_err(|_| RequestError::new(400, "Connection closed"))?;
        let mut connection = Connection {
            stream,
            deadline,
            buffer: Vec::new(),
            offset: 0,
        };
        let mut budget = MAX_HEADER_BYTES;
        let mut line = || {
            connection.line(&mut budget).map_err(|_| {
                if Instant::now() >= deadline {
                    RequestError::new(408, "Request timeout")
                } else if budget == 0 {
                    RequestError::new(431, "Request headers too large")
                } else {
                    RequestError::new(400, "Invalid HTTP request")
                }
            })
        };
        let first = line()?;
        let parts: Vec<_> = first.split(' ').collect();
        if parts.len() != 3 || parts[0].is_empty() || !parts[0].bytes().all(token) {
            return Err(RequestError::new(400, "Invalid request line"));
        }
        if !matches!(parts[2], "HTTP/1.0" | "HTTP/1.1") {
            return Err(RequestError::new(505, "Unsupported HTTP version"));
        }
        if parts[1].len() > 8192 {
            return Err(RequestError::new(414, "Request target too long"));
        }
        request_path(parts[1]).map_err(|_| RequestError::new(400, "Unsupported request target"))?;
        self.head.store(parts[0] == "HEAD", Ordering::Release);
        let mut host = false;
        let mut length = None;
        let mut chunked = false;
        loop {
            let text = line()?;
            if text.is_empty() {
                break;
            }
            let (name, value) =
                field(&text).map_err(|_| RequestError::new(400, "Invalid HTTP header"))?;
            if name.eq_ignore_ascii_case("host") {
                if host
                    || value.is_empty()
                    || value
                        .bytes()
                        .any(|byte| byte <= 32 || b"@/\\?#".contains(&byte))
                {
                    return Err(RequestError::new(400, "Invalid Host header"));
                }
                host = true;
            } else if name.eq_ignore_ascii_case("content-length") {
                if length.is_some()
                    || value.is_empty()
                    || !value.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(RequestError::new(400, "Invalid Content-Length"));
                }
                length = Some(
                    value
                        .parse::<usize>()
                        .map_err(|_| RequestError::new(413, "Request body too large"))?,
                );
            } else if name.eq_ignore_ascii_case("transfer-encoding") {
                if chunked || !value.eq_ignore_ascii_case("chunked") {
                    return Err(RequestError::new(400, "Unsupported Transfer-Encoding"));
                }
                chunked = true;
            } else if name.eq_ignore_ascii_case("content-encoding")
                && !value.eq_ignore_ascii_case("identity")
            {
                return Err(RequestError::new(415, "Unsupported Content-Encoding"));
            } else if name.eq_ignore_ascii_case("expect") {
                return Err(RequestError::new(417, "Expect is unsupported"));
            }
        }
        if parts[2] == "HTTP/1.1" && !host {
            return Err(RequestError::new(400, "Host header required"));
        }
        if length.is_some() && chunked {
            return Err(RequestError::new(400, "Ambiguous body framing"));
        }
        if parts[2] == "HTTP/1.0" && chunked {
            return Err(RequestError::new(
                400,
                "Transfer-Encoding requires HTTP/1.1",
            ));
        }
        if length.is_some_and(|length| length > MAX_BODY_BYTES) {
            return Err(RequestError::new(413, "Request body too large"));
        }
        let bytes = if chunked {
            connection.chunked(&mut budget)
        } else {
            connection.exact(length.unwrap_or(0))
        }
        .map_err(|cause| {
            if Instant::now() >= deadline {
                RequestError::new(408, "Request timeout")
            } else if cause.0.contains("body limit") {
                RequestError::new(413, "Request body too large")
            } else {
                RequestError::new(400, "Invalid request body")
            }
        })?;
        let body = if bytes.is_empty() {
            None
        } else {
            Some(
                String::from_utf8(bytes)
                    .map_err(|_| RequestError::new(400, "Request body must be UTF-8"))?,
            )
        };
        Ok(Request {
            method: parts[0].into(),
            target: parts[1].into(),
            body,
        })
    }

    pub fn respond(&self, status: u16, body: &str, timeout: Duration) -> Result<(), Error> {
        if !(200..=599).contains(&status) || body.len() > MAX_BODY_BYTES {
            return Err(error("Invalid HTTP response"));
        }
        if self.written.swap(true, Ordering::AcqRel) {
            return Err(error("Response already written"));
        }
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| error("Invalid response timeout"))?;
        let mut connection = Connection {
            stream: self.socket()?,
            deadline,
            buffer: Vec::new(),
            offset: 0,
        };
        let reason = match status {
            200 => "OK",
            400 => "Bad Request",
            404 => "Not Found",
            405 => "Method Not Allowed",
            408 => "Request Timeout",
            413 => "Content Too Large",
            422 => "Unprocessable Content",
            500 => "Internal Server Error",
            502 => "Bad Gateway",
            503 => "Service Unavailable",
            _ => "Response",
        };
        let no_body = matches!(status, 204 | 304);
        let length = if no_body {
            String::new()
        } else {
            format!("Content-Length: {}\r\n", body.len())
        };
        connection.write(format!("HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\n{length}Connection: close\r\n\r\n").as_bytes())?;
        if !no_body && !self.head.load(Ordering::Acquire) {
            connection.write(body.as_bytes())?;
        }
        Ok(())
    }

    pub fn reject(&self, error: &RequestError) -> Result<(), Error> {
        let body = crate::json::stringify(&crate::json::Value::Object(vec![(
            "error".into(),
            crate::json::Value::String(error.message.into()),
        )]))
        .map_err(|_| super::error("Cannot encode transport error"))?;
        self.respond(error.status, &body, Duration::from_secs(2))
    }

    pub fn close(&self) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            let stream = self.stream.lock().unwrap().take();
            if let Some(stream) = stream {
                let _ = stream.shutdown(Shutdown::Both);
            }
            if let Some(listener) = self.listener.upgrade() {
                listener.active.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }
}
impl Drop for ServerConnection {
    fn drop(&mut self) {
        self.close();
    }
}

fn token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}
