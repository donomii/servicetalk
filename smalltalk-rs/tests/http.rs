use smalltalk_rs::http::{self, Url};
use smalltalk_rs::runtime::{Runtime, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

fn accept(listener: &TcpListener) -> TcpStream {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                stream
                    .set_write_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                return stream;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "client did not connect");
                thread::sleep(Duration::from_millis(2));
            }
            Err(e) => panic!("accept: {e}"),
        }
    }
}

fn read_request(stream: &mut TcpStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        bytes.push(byte[0]);
        assert!(bytes.len() < http::MAX_HEADER_BYTES);
    }
    let headers = String::from_utf8(bytes.clone()).unwrap();
    let length: usize = headers
        .lines()
        .find_map(|line| line.strip_prefix("Content-Length: "))
        .unwrap()
        .parse()
        .unwrap();
    let start = bytes.len();
    bytes.resize(start + length, 0);
    stream.read_exact(&mut bytes[start..]).unwrap();
    bytes
}

fn server(response: Vec<u8>) -> (String, JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let mut stream = accept(&listener);
        let request = read_request(&mut stream);
        let _ = stream.write_all(&response);
        request
    });
    (url, handle)
}

fn call(response: &[u8]) -> Result<http::Response, http::Error> {
    let (url, handle) = server(response.to_vec());
    let result = http::post(&url, b"{}", Duration::from_secs(1));
    handle.join().unwrap();
    result
}

fn response(status: u16, body: &[u8]) -> Vec<u8> {
    let mut result = format!(
        "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    result.extend_from_slice(body);
    result
}

#[test]
fn numeric_urls_localhost_ipv6_and_request_targets_are_explicit() {
    let url = Url::parse("http://127.0.0.1:1234/messages?x=1").unwrap();
    assert_eq!(url.address.to_string(), "127.0.0.1:1234");
    assert_eq!(url.target, "/messages?x=1");
    assert_eq!(Url::parse("HTTP://LOCALHOST?x=1").unwrap().target, "/?x=1");
    assert_eq!(
        Url::parse("http://localhost").unwrap().address.to_string(),
        "127.0.0.1:80"
    );
    assert_eq!(
        Url::parse("http://[::1]:1234").unwrap().address.to_string(),
        "[::1]:1234"
    );
    for source in [
        "https://127.0.0.1",
        "http://",
        "http://example.com",
        "http://user@127.0.0.1",
        "http://127.0.0.1/#fragment",
        "http://127.0.0.1/\r\nInjected:yes",
        "http://127.0.0.1:0",
        "http://127.0.0.1:65536",
        "http://127.0.0.1:+80",
        "http://[127.0.0.1]",
        "http://[::1",
        "http://127.0.0.1/space here",
    ] {
        assert!(Url::parse(source).is_err(), "{source}");
    }
}

#[test]
fn post_uses_origin_form_host_utf8_byte_length_and_connection_close() {
    let (url, handle) = server(response(200, b"ok"));
    let body = "{\"text\":\"日本語\"}";
    let result = http::post(
        &format!("{url}/messages?q=1"),
        body.as_bytes(),
        Duration::from_secs(1),
    )
    .unwrap();
    assert_eq!(result.body, b"ok");
    let request = String::from_utf8(handle.join().unwrap()).unwrap();
    assert!(request.starts_with("POST /messages?q=1 HTTP/1.1\r\n"));
    assert!(request.contains(&format!(
        "Host: {}\r\n",
        url.strip_prefix("http://").unwrap()
    )));
    assert!(request.contains(&format!("Content-Length: {}\r\n", body.len())));
    assert!(request.contains("Content-Type: application/json\r\n"));
    assert!(request.contains("Connection: close\r\n"));
    assert!(request.ends_with(body));
}

#[test]
fn fixed_length_close_delimited_and_bodyless_responses() {
    assert_eq!(call(&response(200, b"abc")).unwrap().body, b"abc");
    assert_eq!(
        call(b"HTTP/1.0 200 OK\r\n\r\nclosed").unwrap().body,
        b"closed"
    );
    assert!(call(b"HTTP/1.1 204 No Content\r\n\r\n")
        .unwrap()
        .body
        .is_empty());
    assert!(
        call(b"HTTP/1.1 304 Not Modified\r\nContent-Length: 999999999\r\n\r\n")
            .unwrap()
            .body
            .is_empty()
    );
}

#[test]
fn chunked_responses_extensions_trailers_and_informational_headers() {
    let result = call(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nTransfer-Encoding: CHUNKED\r\n\r\n2;extension=yes\r\nab\r\n1\r\nc\r\n0\r\nX-Test: done\r\n\r\n").unwrap();
    assert_eq!(result.status, 200);
    assert_eq!(result.body, b"abc");
    let result = call(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2 \t; extension = \"a;b\"\r\nab\r\n1\t;flag\r\nc\r\n0 \t; done=yes\r\nX-Test: done\r\n\r\n").unwrap();
    assert_eq!(result.body, b"abc");
}

#[test]
fn http10_transfer_encoding_is_rejected_for_get_and_post() {
    for get in [false, true] {
        for raw in [
            "HTTP/1.0 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\na\r\n0\r\n\r\n",
            "HTTP/1.0 304 Not Modified\r\nTransfer-Encoding: chunked\r\n\r\n",
            "HTTP/1.0 100 Continue\r\nTransfer-Encoding: chunked\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n",
        ] {
            let (url, handle) = server(raw.as_bytes().to_vec());
            let result = if get {
                http::get(&url, Duration::from_secs(1))
            } else {
                http::post(&url, b"{}", Duration::from_secs(1))
            };
            handle.join().unwrap();
            assert!(result.is_err(), "get={get}, {raw:?}: {result:?}");
        }
        for raw in [
            "HTTP/1.0 200 OK\r\nContent-Length: 1\r\n\r\na",
            "HTTP/1.0 200 OK\r\n\r\na",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\na\r\n0\r\n\r\n",
        ] {
            let (url, handle) = server(raw.as_bytes().to_vec());
            let result = if get {
                http::get(&url, Duration::from_secs(1))
            } else {
                http::post(&url, b"{}", Duration::from_secs(1))
            };
            handle.join().unwrap();
            assert_eq!(result.unwrap().body, b"a", "get={get}, {raw:?}");
        }
    }
}

#[test]
fn malformed_or_ambiguous_framing_is_rejected() {
    for raw in [
        "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nTransfer-Encoding: chunked\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length: +1\r\n\r\na",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\n\r\n",
        "HTTP/1.1 200 OK\r\n folded: line\r\n\r\n",
        "HTTP/1.1 200 OK\n\n",
        "HTTP/2 200 OK\r\n\r\n",
        "HTTP/1.1 101 Upgrade\r\n\r\n",
        "HTTP/1.1 200\r\n\r\n",
        "HTTP/1.1 200 O\0K\r\n\r\n",
        "HTTP/1.1 200 OK\r\nBad Header: value\r\n\r\n",
    ] {
        assert!(call(raw.as_bytes()).is_err(), "{raw:?}");
    }
}

#[test]
fn incomplete_or_invalid_chunked_and_fixed_bodies_fail() {
    for body in [
        " 1;flag\r\na\r\n0\r\n\r\n",
        "1 \r\na\r\n0\r\n\r\n",
        "1\t\r\na\r\n0\r\n\r\n",
        "1 0;flag\r\na\r\n0\r\n\r\n",
        "0 \r\n\r\n",
    ] {
        let raw = format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{body}");
        assert!(call(raw.as_bytes()).is_err(), "{body:?}");
    }
    for raw in [
        "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\na",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\na",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nx\r\na\r\n",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\naXX",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nContent-Length: 0\r\n\r\n",
    ] {
        assert!(call(raw.as_bytes()).is_err(), "{raw:?}");
    }
}

#[test]
fn response_header_body_and_request_limits_precede_large_allocations() {
    let raw = format!(
        "HTTP/1.1 200 OK\r\nX-Large: {}\r\n\r\n",
        "a".repeat(http::MAX_HEADER_BYTES)
    );
    assert!(call(raw.as_bytes()).is_err());
    let raw = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
        http::MAX_BODY_BYTES + 1
    );
    assert!(call(raw.as_bytes()).is_err());
    let raw = format!(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n",
        http::MAX_BODY_BYTES + 1
    );
    assert!(call(raw.as_bytes()).is_err());
    assert!(http::post(
        "http://127.0.0.1:1",
        &vec![0; http::MAX_BODY_BYTES + 1],
        Duration::from_secs(1)
    )
    .is_err());
    assert!(http::post("http://127.0.0.1:1", b"", Duration::ZERO).is_err());
}

#[test]
fn one_deadline_bounds_slow_progress_without_resetting_on_each_read() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let mut stream = accept(&listener);
        read_request(&mut stream);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 40\r\n\r\n")
            .unwrap();
        for _ in 0..40 {
            if stream.write_all(b"x").is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
    });
    let start = Instant::now();
    let result = http::post(&url, b"{}", Duration::from_millis(200));
    let elapsed = start.elapsed();
    handle.join().unwrap();
    assert!(result.is_err());
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
}

#[test]
fn redirects_and_error_statuses_are_returned_without_following_or_retrying() {
    let result = call(b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/elsewhere\r\nContent-Length: 4\r\n\r\nstop").unwrap();
    assert_eq!(result.status, 302);
    assert_eq!(result.body, b"stop");
    assert_eq!(call(&response(503, b"busy")).unwrap().status, 503);
}

#[test]
fn smalltalk_client_exposes_response_status_contents_and_close() {
    let (url, handle) = server(response(503, b"busy"));
    let mut runtime = Runtime::new();
    let result = runtime.eval(&format!("| client answer | client := ZnClient new url: '{url}'; entity: (ZnEntity json: '{{}}'); yourself. answer := client post. {{client response code. answer. client contents. client close == client}}"));
    handle.join().unwrap();
    let result = result.unwrap();
    assert_eq!(
        runtime.json_stringify(&result).unwrap(),
        "[503,\"busy\",\"busy\",true]"
    );
}

#[test]
fn unchanged_smalltalk_proxy_executes_dnu_and_builds_the_wire_message() {
    let (url, handle) = server(response(200, b"{\"result\":7}"));
    let mut runtime = Runtime::new();
    runtime
        .load_file(include_str!("../../src/ServiceTalk.st"))
        .unwrap();
    let result = runtime.eval(&format!("(STRemoteObject at: '{url}') add: 3"));
    let request = String::from_utf8(handle.join().unwrap()).unwrap();
    assert_eq!(result.unwrap(), Value::Integer(7));
    let (_, body) = request.split_once("\r\n\r\n").unwrap();
    let expected = smalltalk_rs::json::parse("{\"selector\":\"add:\",\"arguments\":[3]}").unwrap();
    assert_eq!(smalltalk_rs::json::parse(body).unwrap(), expected);
    assert!(request.starts_with("POST /messages HTTP/1.1"));
}

#[test]
fn original_proxy_wraps_invalid_utf8_as_remote_error_and_options_fail_explicitly() {
    let (url, handle) = server(response(200, &[255]));
    let mut runtime = Runtime::new();
    runtime
        .load_file(include_str!("../../src/ServiceTalk.st"))
        .unwrap();
    let result = runtime.eval(&format!(
        "[ (STRemoteObject at: '{url}') value ] on: STRemoteError do: [ :error | true ]"
    ));
    handle.join().unwrap();
    assert_eq!(result.unwrap(), Value::Boolean(true));
    assert!(runtime.eval("ZnClient new followRedirects: true").is_err());
    assert!(runtime.eval("ZnClient new numberOfRetries: 1").is_err());
}

#[test]
fn get_uses_the_existing_bounded_response_parser_and_smalltalk_client_protocol() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let mut stream = accept(&listener);
            let request = read_request(&mut stream);
            assert!(request.starts_with(b"GET /health HTTP/1.1\r\n"));
            assert!(request.ends_with(b"\r\n\r\n"));
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"status\":\"ok\"}").unwrap();
        }
    });
    let url = format!("http://127.0.0.1:{port}/health");
    let response = http::get(&url, Duration::from_secs(1)).unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.body, br#"{"status":"ok"}"#);
    let mut runtime = Runtime::new();
    let result = runtime.eval(&format!("| client | client := ZnClient new. client timeout: 1; url: '{url}'; get. client response code")).unwrap();
    assert_eq!(result, Value::Integer(200));
    server.join().unwrap();
}
