use smalltalk_rs::http::{
    server::{Listener, Request, RequestError},
    MAX_BODY_BYTES,
};
use smalltalk_rs::runtime::Runtime;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

fn parse(raw: &[u8]) -> Result<Request, RequestError> {
    let listener = Listener::bind(0, 1).unwrap();
    let mut client = TcpStream::connect(("127.0.0.1", listener.port().unwrap())).unwrap();
    client.write_all(raw).unwrap();
    client.shutdown(Shutdown::Write).unwrap();
    let connection = listener.accept().unwrap().unwrap();
    connection.read_request(Duration::from_millis(200))
}

#[test]
fn request_methods_targets_utf8_and_empty_entities_have_explicit_values() {
    assert_eq!(
        parse(b"GET /health?x=1 HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap(),
        Request {
            method: "GET".into(),
            target: "/health?x=1".into(),
            body: None
        }
    );
    assert_eq!(
        parse(b"POST /messages HTTP/1.0\r\nContent-Length: 0\r\n\r\n")
            .unwrap()
            .body,
        None
    );
    let body = "{\"id\":\"予約😀\"}";
    let raw = format!(
        "POST /messages HTTP/1.1\r\nHost: local\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    assert_eq!(parse(raw.as_bytes()).unwrap().body, Some(body.into()));
}

#[test]
fn chunked_requests_extensions_and_trailers_are_decoded_once() {
    assert_eq!(parse(b"POST /messages HTTP/1.1\r\nHost: local\r\nTransfer-Encoding: chunked\r\n\r\n3;foo=bar\r\nabc\r\n2\r\nde\r\n0\r\nX-Trace: ok\r\n\r\n").unwrap().body, Some("abcde".into()));
    assert_eq!(parse(b"POST /messages HTTP/1.1\r\nHost: local\r\nTransfer-Encoding: chunked\r\n\r\n3 \t; foo = \"a;b\"\r\nabc\r\n2\t;flag\r\nde\r\n0 \t; done=yes\r\nX-Trace: ok\r\n\r\n").unwrap().body, Some("abcde".into()));
    for body in [
        "X\r\n",
        " 1;flag\r\na\r\n0\r\n\r\n",
        "1 \r\na\r\n0\r\n\r\n",
        "1\t\r\na\r\n0\r\n\r\n",
        "1 0;flag\r\na\r\n0\r\n\r\n",
        "0 \r\n\r\n",
        "1\r\naXX",
        "2\r\na",
        "0\r\nContent-Length: 1\r\n\r\n",
    ] {
        let raw = format!(
            "POST /messages HTTP/1.1\r\nHost: local\r\nTransfer-Encoding: chunked\r\n\r\n{body}"
        );
        assert_eq!(parse(raw.as_bytes()).unwrap_err().status, 400);
    }
}

#[test]
fn malformed_and_ambiguous_requests_are_rejected_before_dispatch() {
    for raw in [
        "GET / HTTP/1.1\r\n\r\n",
        "GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n",
        "GET / HTTP/1.1\r\nHost: bad host\r\n\r\n",
        "POST / HTTP/1.0\r\nTransfer-Encoding: chunked\r\n\r\n",
        "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 0\r\nContent-Length: 0\r\n\r\n",
        "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 0\r\nTransfer-Encoding: chunked\r\n\r\n",
        "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: -1\r\n\r\n",
        "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: gzip\r\n\r\n",
        "GET / HTTP/1.1\r\nHost: a\r\n folded: value\r\n\r\n",
        "GET / HTTP/1.1\nHost: a\n\n",
        "GET  / HTTP/1.1\r\nHost: a\r\n\r\n",
        "G(ET / HTTP/1.1\r\nHost: a\r\n\r\n",
        "GET http://local/ HTTP/1.1\r\nHost: a\r\n\r\n",
        "GET /%ff HTTP/1.1\r\nHost: a\r\n\r\n",
        "GET /../health HTTP/1.1\r\nHost: a\r\n\r\n",
    ] {
        assert_eq!(parse(raw.as_bytes()).unwrap_err().status, 400, "{raw:?}");
    }
    assert_eq!(
        parse(b"POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 2\r\n\r\nx")
            .unwrap_err()
            .status,
        400
    );
    assert_eq!(
        parse(b"POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 1\r\n\r\n\xff")
            .unwrap_err()
            .status,
        400
    );
}

#[test]
fn version_expect_encoding_and_size_failures_have_bounded_statuses() {
    for (raw, status) in [
        ("GET / HTTP/2.0\r\nHost: a\r\n\r\n".to_owned(), 505),
        (
            "POST / HTTP/1.1\r\nHost: a\r\nExpect: 100-continue\r\n\r\n".into(),
            417,
        ),
        (
            "POST / HTTP/1.1\r\nHost: a\r\nContent-Encoding: gzip\r\n\r\n".into(),
            415,
        ),
        (
            format!(
                "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: {}\r\n\r\n",
                MAX_BODY_BYTES + 1
            ),
            413,
        ),
        (
            format!("GET /{} HTTP/1.1\r\nHost: a\r\n\r\n", "a".repeat(8192)),
            414,
        ),
        (
            format!(
                "GET / HTTP/1.1\r\nHost: a\r\nX: {}\r\n\r\n",
                "a".repeat(17000)
            ),
            431,
        ),
    ] {
        assert_eq!(parse(raw.as_bytes()).unwrap_err().status, status);
    }
}

#[test]
fn a_slow_request_has_one_deadline_for_all_progress() {
    let listener = Listener::bind(0, 1).unwrap();
    let mut client = TcpStream::connect(("127.0.0.1", listener.port().unwrap())).unwrap();
    let connection = listener.accept().unwrap().unwrap();
    let writer = thread::spawn(move || {
        for byte in b"GET / HTTP/1.1\r\n" {
            if client.write_all(&[*byte]).is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
    });
    let start = Instant::now();
    assert_eq!(
        connection
            .read_request(Duration::from_millis(100))
            .unwrap_err()
            .status,
        408
    );
    assert!(start.elapsed() < Duration::from_millis(500));
    connection.close();
    writer.join().unwrap();
}

#[test]
fn response_uses_utf8_byte_length_and_head_suppresses_only_the_body() {
    for method in ["GET", "HEAD"] {
        let listener = Listener::bind(0, 1).unwrap();
        let mut client = TcpStream::connect(("127.0.0.1", listener.port().unwrap())).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        client
            .write_all(format!("{method} / HTTP/1.1\r\nHost: a\r\n\r\n").as_bytes())
            .unwrap();
        let connection = listener.accept().unwrap().unwrap();
        connection.read_request(Duration::from_secs(1)).unwrap();
        let body = "{\"日\":1}";
        assert!(connection
            .respond(199, body, Duration::from_secs(1))
            .is_err());
        connection
            .respond(422, body, Duration::from_secs(1))
            .unwrap();
        assert!(connection
            .respond(200, body, Duration::from_secs(1))
            .is_err());
        connection.close();
        let mut reply = String::new();
        client.read_to_string(&mut reply).unwrap();
        let (headers, contents) = reply.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 422 "));
        assert!(headers.contains(&format!("Content-Length: {}", body.len())));
        assert!(headers.contains("Connection: close"));
        assert_eq!(contents, if method == "HEAD" { "" } else { body });
    }
    for status in [204, 304] {
        let listener = Listener::bind(0, 1).unwrap();
        let mut client = TcpStream::connect(("127.0.0.1", listener.port().unwrap())).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let connection = listener.accept().unwrap().unwrap();
        connection
            .respond(status, "ignored", Duration::from_secs(1))
            .unwrap();
        connection.close();
        let mut reply = String::new();
        client.read_to_string(&mut reply).unwrap();
        assert!(!reply.contains("Content-Length:"));
        assert!(reply.ends_with("\r\n\r\n"));
    }
}

#[test]
fn listener_close_interrupts_accept_and_incomplete_reads() {
    let listener = Listener::bind(0, 1).unwrap();
    let clone = Arc::clone(&listener);
    let accept = thread::spawn(move || clone.accept().unwrap().is_none());
    listener.close();
    assert!(accept.join().unwrap());
    let listener = Listener::bind(0, 1).unwrap();
    let _client = TcpStream::connect(("127.0.0.1", listener.port().unwrap())).unwrap();
    let connection = listener.accept().unwrap().unwrap();
    let reader = thread::spawn(move || connection.read_request(Duration::from_secs(2)).is_err());
    let start = Instant::now();
    listener.close();
    assert!(reader.join().unwrap());
    assert!(start.elapsed() < Duration::from_millis(500));
}

#[test]
fn closing_connections_returns_capacity_even_when_handles_are_retained() {
    let listener = Listener::bind(0, 1).unwrap();
    let mut retained = Vec::new();
    for _ in 0..150 {
        let _client = TcpStream::connect(("127.0.0.1", listener.port().unwrap())).unwrap();
        let connection = listener.accept().unwrap().unwrap();
        connection.close();
        retained.push(connection);
    }
    listener.close();
    assert!(listener.accept().unwrap().is_none());
}

#[test]
fn original_service_start_stop_and_runtime_drop_release_listener_processes() {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let port = Listener::bind(0, 1).unwrap();
        let number = port.port().unwrap();
        port.close();
        {
            let mut runtime = Runtime::new();
            runtime
                .load_file(include_str!("../../src/ServiceTalk.st"))
                .unwrap();
            let service = runtime
                .eval(&format!(
                    "STService on: STCounter new exports: #(value add:) port: {number}"
                ))
                .unwrap();
            runtime
                .eval("Semaphore new waitTimeoutMilliseconds: 20")
                .unwrap();
            runtime.send_message(&service, "stop", &[]).unwrap();
            assert!(runtime.process_failures().is_empty());
            // A second active listener is left to the root Drop cleanup.
            runtime
                .eval(&format!(
                    "STService on: STCounter new exports: #(value add:) port: {number}"
                ))
                .unwrap();
            runtime
                .eval("Semaphore new waitTimeoutMilliseconds: 20")
                .unwrap();
        }
        let listener = Listener::bind(number, 1).unwrap();
        listener.close();
        send.send(()).unwrap();
    });
    receive
        .recv_timeout(Duration::from_secs(3))
        .expect("service cleanup hung");
}

#[test]
fn original_start_failure_terminates_its_mailbox_worker() {
    let listener = Listener::bind(0, 1).unwrap();
    let mut runtime = Runtime::new();
    runtime
        .load_file(include_str!("../../src/ServiceTalk.st"))
        .unwrap();
    assert!(runtime
        .eval(&format!(
            "STService on: STCounter new exports: #(value) port: {}",
            listener.port().unwrap()
        ))
        .is_err());
    assert!(runtime.process_failures().is_empty());
}
