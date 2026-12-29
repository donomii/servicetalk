use smalltalk_rs::http::request_path;
use smalltalk_rs::runtime::{Runtime, Value};

fn runtime() -> Runtime {
    let mut runtime = Runtime::new();
    runtime
        .load_file(include_str!("../../src/ServiceTalk.st"))
        .unwrap();
    runtime
        .load_file(include_str!("../../tests/fixtures/dispatch.st"))
        .unwrap();
    runtime
}

fn truth(runtime: &mut Runtime, source: &str) {
    assert_eq!(
        runtime.eval(source).unwrap(),
        Value::Boolean(true),
        "{source}"
    );
}

#[test]
fn origin_form_paths_decode_once_preserve_slashes_and_ignore_queries() {
    for (target, path) in [
        ("/", ""),
        ("/health", "health"),
        ("/health?x=/messages", "health"),
        ("/%68ealth", "health"),
        ("//health", "/health"),
        ("/health/", "health/"),
        ("/a//b", "a//b"),
        ("/a%2Fb", "a/b"),
        ("/%E6%97%A5%F0%9F%98%80", "日😀"),
        ("/a+b", "a+b"),
        ("/%252e", "%2e"),
    ] {
        assert_eq!(request_path(target).unwrap(), path);
    }
    assert!(request_path(&format!("/{}", "a".repeat(8191))).is_ok());
}

#[test]
fn unsupported_or_invalid_targets_fail_explicitly_without_panics() {
    for target in [
        "",
        "health",
        "http://localhost/health",
        "*",
        "/a b",
        "/日",
        "/a#fragment",
        "/%",
        "/%a",
        "/%gg",
        "/%ff",
        "/%c0%af",
        "/%00",
        "/%0a",
        "/a\r\nb",
        "/a/../health",
        "/%2e/health",
        "/a/%2E%2e/health",
    ] {
        assert!(request_path(target).is_err(), "{target:?}");
    }
    assert!(request_path(&format!("/{}", "a".repeat(8192))).is_err());
    let mut runtime = runtime();
    truth(
        &mut runtime,
        "[ ZnUrl fromString: '/%' ] on: Error do: [ true ]",
    );
}

#[test]
fn request_and_response_objects_keep_entity_status_and_uri_protocols() {
    let mut runtime = runtime();
    truth(&mut runtime, "| request | request := ZnRequest get: '/health'. (request method = #GET) and: [ request uri path = 'health' and: [ request hasEntity not and: [ request contents isNil ] ] ]");
    truth(&mut runtime, "| request entity url | url := ZnUrl fromString: '/messages?x=1'. entity := ZnEntity json: '日😀'. request := ZnRequest post: url. request entity: entity. (request uri == url) and: [ request hasEntity and: [ request entity == entity and: [ request contents = '日😀' ] ] ]");
    truth(&mut runtime, "| response line entity | entity := ZnEntity json: 'body'. response := ZnResponse ok: entity. line := ZnStatusLine code: 422. response statusLine: line. line code: 503. (response code = 503) and: [ response statusLine == line and: [ response entity == entity and: [ response contents = 'body' ] ] ]");
    truth(&mut runtime, "| request | request := ZnRequest post: '/messages'. request entity: (ZnEntity json: ''). request hasEntity and: [ request contents = '' ]");
}

#[test]
fn router_uses_original_exports_arity_and_successful_json_response() {
    let mut runtime = runtime();
    truth(&mut runtime, "| service reply | service := STDispatchService new receiver: STCounter new exports: #(value add:). reply := service replyTo: '/messages' method: #POST body: '{\"selector\":\"add:\",\"arguments\":[7]}'. (reply at: 1) = 200 and: [ ((reply at: 2) at: 'result') = 7 ]");
    truth(&mut runtime, "| service reply | service := STDispatchService new receiver: STCounter new exports: #(value add:). reply := service replyTo: '/capabilities' method: #GET body: nil. ((reply at: 2) at: 'messages') = {Dictionary newFrom: {'selector' -> 'value'. 'arity' -> 0}. Dictionary newFrom: {'selector' -> 'add:'. 'arity' -> 1}}");
}

#[test]
fn validation_failures_cannot_mutate_the_receiver_and_later_calls_still_work() {
    let mut runtime = runtime();
    truth(&mut runtime, "| counter service bad good | counter := STCounter new. service := STDispatchService new receiver: counter exports: #(value add:). bad := service replyTo: '/messages' method: #POST body: '{\"selector\":\"add:\",\"arguments\":[1,2]}'. good := service replyTo: '/messages' method: #POST body: '{\"selector\":\"add:\",\"arguments\":[3]}'. ((bad at: 1) = 400) and: [ (good at: 1) = 200 and: [ counter value = 3 ] ]");
    truth(&mut runtime, "| service reply | service := STDispatchService new receiver: STCounter new exports: #(value). reply := service replyTo: '/messages' method: #POST body: '{\"selector\":\"add:\",\"arguments\":[8]}'. ((reply at: 1) = 404) and: [ ((reply at: 2) at: 'error') = 'Message not exported' ]");
}

#[test]
fn typed_failures_use_original_status_mapping_and_response_serialization() {
    let mut runtime = runtime();
    for (selector, status, message) in [
        ("remote", 502, "peer offline"),
        ("storage", 503, "journal unavailable"),
        ("local", 422, "invalid operation"),
    ] {
        truth(&mut runtime, &format!("| service reply | service := STDispatchService new receiver: STDispatchFaults new exports: #(remote storage local). reply := service replyTo: '/messages' method: #POST body: '{{\"selector\":\"{selector}\",\"arguments\":[]}}'. ((reply at: 1) = {status}) and: [ ((reply at: 2) at: 'error') = '{message}' ]"));
    }
    truth(&mut runtime, "| service reply | service := STDispatchService new receiver: STDispatchFaults new exports: #(unencodable). reply := service replyTo: '/messages' method: #POST body: '{\"selector\":\"unencodable\",\"arguments\":[]}'. (reply at: 1) = 422");
}

#[test]
fn search_and_filter_evaluate_once_preserve_identity_order_and_nonlocal_return() {
    let mut runtime = runtime();
    truth(&mut runtime, "| count found fallback | count := 0. fallback := false. found := #(1 2 3) detect: [ :n | count := count + 1. n = 2 ] ifNone: [ fallback := true ]. (found = 2) and: [ count = 2 and: [ fallback not ] ]");
    truth(
        &mut runtime,
        "(#() detect: [ :n | false ] ifNone: [ 7 ]) = 7",
    );
    truth(&mut runtime, "| item source selected count | item := {1}. source := {nil. item. 2. item}. count := 0. selected := source select: [ :each | count := count + 1. each == item ]. (selected size = 2) and: [ (selected at: 1) == item and: [ (selected at: 2) == item and: [ count = 4 and: [ source size = 4 ] ] ] ]");
    truth(
        &mut runtime,
        "| filtered | filtered := #(1 2) select: [ :n | false ]. filtered = #()",
    );
    truth(&mut runtime, "| filtered | filtered := #(1 2) select: [ :n | true ]. filtered at: 1 put: 9. filtered = #(9 2)");
    assert_eq!(
        runtime
            .eval("#(1 2) detect: [ :n | ^ n + 7 ] ifNone: [ 0 ]")
            .unwrap(),
        Value::Integer(8)
    );
    assert!(runtime
        .eval("#(1) select: [ :n | self error: 'predicate failure' ]")
        .is_err());
}

#[test]
fn original_pending_order_listing_is_sorted_and_returns_defensive_copies() {
    let mut runtime = runtime();
    truth(&mut runtime, "| orders pending | orders := STOrders new inventory: STInventory new. [ orders place: 'missing' quantity: 1 withId: 'z' ] on: Error do: [ :e | nil ]. [ orders place: 'missing' quantity: 1 withId: 'a' ] on: Error do: [ :e | nil ]. orders place: 'pen' quantity: 1 withId: 'done'. pending := orders pendingOrders. (pending at: 1) at: 'status' put: 'changed'. (pending size = 2) and: [ ((pending at: 1) at: 'id') = 'a' and: [ ((pending at: 2) at: 'id') = 'z' and: [ ((orders order: 'a') at: 'status') = 'pending' ] ] ]");
}
