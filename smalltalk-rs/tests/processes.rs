use smalltalk_rs::runtime::{Runtime, RuntimeError};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

fn execute(source: &str) -> (String, Vec<(usize, RuntimeError)>) {
    let source = source.to_owned();
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        // Send only after Drop completes, so a leaked/jammed worker fails the
        // same bounded test rather than silently surviving its evaluation.
        let result = {
            let mut runtime = Runtime::new();
            runtime
                .load_file(include_str!("../../src/ServiceTalk.st"))
                .unwrap();
            runtime
                .load_file(include_str!("../../tests/fixtures/mailbox.st"))
                .unwrap();
            let value = runtime.eval(&source).unwrap();
            (
                runtime.json_stringify(&value).unwrap(),
                runtime.process_failures(),
            )
        };
        let _ = send.send(result);
    });
    receive
        .recv_timeout(Duration::from_secs(5))
        .expect("process evaluation or shutdown hung")
}

fn agrees(source: &str, expected: &str) {
    let (value, errors) = execute(source);
    assert_eq!(value, expected);
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn signals_are_counted_timeouts_are_distinct_and_critical_releases_on_errors() {
    agrees("| sem | sem := Semaphore new. sem signal; signal. {sem waitTimeoutMilliseconds: 0. sem waitTimeoutMilliseconds: 0. sem waitTimeoutMilliseconds: 5}", "[false,false,true]");
    agrees("| mutex value | mutex := Semaphore forMutualExclusion. [ mutex critical: [ self error: 'fail' ] ] on: Error do: [ :e | nil ]. value := mutex critical: [ 7 ]. {value. mutex waitTimeoutMilliseconds: 0. mutex waitTimeoutMilliseconds: 0}", "[7,false,true]");
}

#[test]
fn forked_blocks_share_captured_cells_and_identity_but_have_separate_stacks() {
    agrees("| done count process parent | done := Semaphore new. count := 0. parent := Processor activeProcess. process := [ count := count + 3. done signal ] fork. (done waitTimeoutMilliseconds: 1000) ifTrue: [ self error: 'worker timeout' ]. {count. process isTerminated. parent == Processor activeProcess. process == parent}", "[3,true,true,false]");
}

#[test]
fn queues_preserve_fifo_including_nil_and_block_without_polling() {
    agrees("| queue done result | queue := SharedQueue new. done := Semaphore new. [ result := {queue next. queue next. queue next}. done signal ] forkAt: 50. queue nextPut: nil; nextPut: 2; nextPut: 3. (done waitTimeoutMilliseconds: 1000) ifTrue: [ self error: 'queue timeout' ]. {result. queue size. queue isEmpty}", "[[null,2,3],0,true]");
}

#[test]
fn semaphore_waiters_are_fifo_and_high_priority_wakeups_run_first() {
    agrees("| sem done trace | sem := Semaphore new. done := Semaphore new. trace := #(). 1 to: 3 do: [ :index | [ sem wait. trace := {trace. index}. done signal ] forkAt: 50 ]. sem signal; signal; signal. 1 to: 3 do: [ :index | (done waitTimeoutMilliseconds: 1000) ifTrue: [ self error: 'waiter timeout' ] ]. trace", "[[[[],1],2],3]");
    agrees(
        "| trace | trace := ''. [ trace := trace , 'H' ] forkAt: 50. trace := trace , 'P'. trace",
        "\"HP\"",
    );
}

#[test]
fn critical_sections_serialize_shared_updates_across_explicit_yields() {
    agrees("| mutex done count | mutex := Semaphore forMutualExclusion. done := Semaphore new. count := 0. 1 to: 12 do: [ :index | [ 1 to: 40 do: [ :n | mutex critical: [ | old | old := count. Processor yield. count := old + 1 ] ]. done signal ] fork ]. 1 to: 12 do: [ :index | (done waitTimeoutMilliseconds: 2000) ifTrue: [ self error: 'mutex timeout' ] ]. count", "480");
}

#[test]
fn termination_of_waiting_process_runs_ensure_and_is_synchronous() {
    agrees("| sem process trace | sem := Semaphore new. trace := ''. process := [ [ sem wait ] ensure: [ trace := trace , 'C' ] ] forkAt: 50. process terminate. process terminate. {trace. process isTerminated}", "[\"C\",true]");
    agrees("| queue process trace done value | queue := SharedQueue new. trace := ''. done := Semaphore new. process := [ [ queue next ] ensure: [ trace := 'C' ] ] forkAt: 50. process terminate. [ value := queue next. done signal ] forkAt: 50. queue nextPut: 9. (done waitTimeoutMilliseconds: 1000) ifTrue: [ self error: 'replacement timeout' ]. {trace. value}", "[\"C\",9]");
}

#[test]
fn cancellation_cannot_leak_reserved_mutex_permits() {
    agrees("| mutex process | mutex := Semaphore forMutualExclusion. mutex wait. process := [ mutex critical: [ 7 ] ] fork. Processor yield. mutex signal. process terminate. {mutex waitTimeoutMilliseconds: 0. mutex waitTimeoutMilliseconds: 0}", "[false,true]");
    agrees("| mutex process trace | mutex := Semaphore forMutualExclusion. trace := ''. process := [ mutex critical: [ [ Semaphore new wait ] ensure: [ trace := 'C' ] ] ] forkAt: 50. process terminate. {trace. mutex waitTimeoutMilliseconds: 0. mutex waitTimeoutMilliseconds: 0}", "[\"C\",false,true]");
}

#[test]
fn child_faults_do_not_enter_parent_handlers_and_are_retained_for_diagnostics() {
    let (value, failures) = execute("| caught process | caught := false. [ process := [ Error signal: 'child failed' ] forkAt: 50 ] on: Error do: [ :e | caught := true ]. {caught. process isTerminated}");
    assert_eq!(value, "[false,true]");
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].1 .0, "child failed");
}

#[test]
fn equal_priority_processes_make_progress_at_interpreter_safe_points() {
    agrees("| count process | count := 0. process := [ [ count < 1000 ] whileTrue: [ count := count + 1 ] ] fork. 1 to: 400 do: [ :n | n + 1 ]. process terminate. count > 0", "true");
}

#[test]
fn nonlocal_returns_cannot_jump_into_another_process() {
    agrees("| done caught process | done := Semaphore new. caught := false. process := [ [ [ ^ 9 ] value ] on: Error do: [ :e | caught := true ]. done signal ] forkAt: 50. (done waitTimeoutMilliseconds: 1000) ifTrue: [ self error: 'return timeout' ]. {caught. process isTerminated}", "[true,true]");
}

#[test]
fn original_service_mailbox_serializes_calls_and_enforces_32_slot_admission() {
    agrees("| service counter done replies | counter := STCounter new. service := STMailboxService new receiver: counter exports: #(value add:); startMailbox; yourself. done := Semaphore new. replies := Array new: 40. 1 to: 40 do: [ :index | [ replies at: index put: (service enqueue: #add: arguments: #(1)) code. done signal ] fork ]. 1 to: 40 do: [ :index | (done waitTimeoutMilliseconds: 2000) ifTrue: [ self error: 'mailbox timeout' ] ]. service stop. {(replies select: [ :code | code = 200 ]) size. (replies select: [ :code | code = 503 ]) size. counter value. service outstandingCount}", "[32,8,32,0]");
}

#[test]
fn original_mailbox_releases_slots_after_receiver_errors_and_remains_usable() {
    agrees("| service first second | service := STMailboxService new receiver: STCounter new exports: #(value add:); startMailbox; yourself. first := (service enqueue: #add: arguments: #(-1)) code. second := (service enqueue: #add: arguments: #(3)) code. service stop. {first. second. service outstandingCount}", "[422,200,0]");
}

#[test]
fn cancelled_callers_keep_admission_until_work_finishes_and_inspection_bypasses_mailbox() {
    agrees("| service counter gate entered done callers busy health capabilities arity hidden before cancelled | counter := STCounter new. gate := Semaphore new. entered := Semaphore new. done := Semaphore new. callers := Array new: 32. service := STGatedMailboxService new receiver: counter exports: #(value add:); pauseOn: gate notify: entered; startMailbox; yourself. 1 to: 32 do: [ :index | callers at: index put: [ [ service enqueue: #add: arguments: #(1) ] ensure: [ done signal ] ] fork ]. (entered waitTimeoutMilliseconds: 1000) ifTrue: [ self error: 'gate timeout' ]. before := service outstandingCount. (callers at: 1) terminate. cancelled := service outstandingCount. busy := (service enqueue: #add: arguments: #(9)) code. health := (service handleRequest: (ZnRequest get: '/health')) code. capabilities := (service handleRequest: (ZnRequest get: '/capabilities')) code. arity := (service dispatch: (Dictionary newFrom: {'selector' -> 'add:'. 'arguments' -> #()})) code. hidden := (service dispatch: (Dictionary newFrom: {'selector' -> 'initialize'. 'arguments' -> #()})) code. gate signal. 1 to: 32 do: [ :index | (done waitTimeoutMilliseconds: 2000) ifTrue: [ self error: 'drain timeout' ] ]. service stop. {busy. health. capabilities. arity. hidden. before. cancelled. counter value. service outstandingCount}", "[503,200,200,400,404,32,32,32,0]");
}

#[test]
fn outbound_http_wait_does_not_freeze_other_smalltalk_processes() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(std::time::Instant::now() < deadline);
                    thread::sleep(Duration::from_millis(2));
                }
                Err(error) => panic!("{error}"),
            }
        };
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            request.push(byte[0]);
        }
        let headers = String::from_utf8(request).unwrap();
        let length: usize = headers
            .lines()
            .find_map(|line| line.strip_prefix("Content-Length: "))
            .unwrap()
            .parse()
            .unwrap();
        stream.read_exact(&mut vec![0; length]).unwrap();
        thread::sleep(Duration::from_millis(200));
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\n{\"result\":7}")
            .unwrap();
    });
    agrees(&format!("| done finished progressed result | done := Semaphore new. finished := false. [ result := (STRemoteObject at: 'http://127.0.0.1:{port}') value. finished := true. done signal ] forkAt: 50. progressed := finished not. (done waitTimeoutMilliseconds: 2000) ifTrue: [ self error: 'HTTP worker timeout' ]. {{progressed. result}}"), "[true,7]");
    server.join().unwrap();
}

#[test]
fn runtime_drop_cancels_and_joins_waiting_workers() {
    agrees("[ SharedQueue new next ] forkAt: 50. nil", "null");
    agrees(
        "[ [ Semaphore new wait ] ensure: [ Semaphore new wait ] ] forkAt: 50. nil",
        "null",
    );
}

#[test]
fn invalid_priorities_blocks_and_timeouts_are_catchable() {
    agrees("{[ [] forkAt: 0 ] on: Error do: [ :e | true ]. [ [] forkAt: 81 ] on: Error do: [ :e | true ]. [ [ :x | x ] fork ] on: Error do: [ :e | true ]. [ Semaphore new waitTimeoutMilliseconds: -1 ] on: Error do: [ :e | true ]}", "[true,true,true,true]");
    agrees("{[ Semaphore new copy ] on: Error do: [ :e | true ]. [ SharedQueue new copy ] on: Error do: [ :e | true ]. [ Processor activeProcess copy ] on: Error do: [ :e | true ]}", "[true,true,true]");
}

#[test]
fn environment_overrides_are_image_local_shared_with_processes_and_leave_os_unchanged() {
    let name = "ST_SMALLTALK_RS_IMAGE_TEST";
    let before = std::env::var_os(name);
    let mut first = Runtime::new();
    let mut second = Runtime::new();
    first.set_environment_variable(name, "first");
    second.set_environment_variable(name, "second");
    let source = format!("Smalltalk os environment at: '{name}'");
    let a = first.eval(&source).unwrap();
    let b = second.eval(&source).unwrap();
    assert_eq!(first.json_stringify(&a).unwrap(), "\"first\"");
    assert_eq!(second.json_stringify(&b).unwrap(), "\"second\"");
    let value = first
        .eval(&format!(
            "| queue | queue := SharedQueue new. [ queue nextPut: ({source}) ] fork. queue next"
        ))
        .unwrap();
    assert_eq!(first.json_stringify(&value).unwrap(), "\"first\"");
    assert_eq!(std::env::var_os(name), before);
}

#[test]
fn dynamic_bindings_are_nested_per_class_and_restore_after_errors_and_returns() {
    let mut runtime = Runtime::new();
    runtime
        .load_file(include_str!("../../src/ServiceTalk.st"))
        .unwrap();
    runtime
        .load_file(include_str!("../../tests/fixtures/mailbox.st"))
        .unwrap();
    let result = runtime.eval("STRequestContext value: 1 during: [ [ STRequestContext value: 2 during: [ self error: 'test' ] ] on: Error do: [ :e | STRequestContext value ] ]").unwrap();
    assert_eq!(runtime.json_stringify(&result).unwrap(), "2");
    let result = runtime
        .eval("STRequestContext value: 3 during: [ ^ 9 ]")
        .unwrap();
    assert_eq!(runtime.json_stringify(&result).unwrap(), "9");
    let result = runtime
        .eval("{STRequestContext value. STOtherRequestContext value}")
        .unwrap();
    assert_eq!(runtime.json_stringify(&result).unwrap(), "[null,null]");
    let result = runtime.eval("STRequestContext value: 4 during: [ STOtherRequestContext value: 5 during: [ {STRequestContext value. STOtherRequestContext value} ] ]").unwrap();
    assert_eq!(runtime.json_stringify(&result).unwrap(), "[4,5]");
    assert!(runtime
        .eval("STRequestContext value: 7 during: [ [ true ] whileTrue: [ 1 ] ]")
        .is_err());
    let result = runtime.eval("STRequestContext value").unwrap();
    assert_eq!(runtime.json_stringify(&result).unwrap(), "null");
}

#[test]
fn dynamic_bindings_are_not_inherited_and_child_cleanup_cannot_change_parent() {
    agrees("| done child parent | done := Semaphore new. parent := STRequestContext value: 7 during: [ [ child := STRequestContext value. STRequestContext value: 8 during: [ Processor yield ]. done signal ] fork. done wait. STRequestContext value ]. {parent. child. STRequestContext value}", "[7,null,null]");
    agrees("| child after | child := [ [ STRequestContext value: 7 during: [ Semaphore new wait ] ] ensure: [ after := STRequestContext value ] ] forkAt: 50. child terminate. {after. STRequestContext value}", "[null,null]");
}
