use smalltalk_rs::runtime::{Runtime, Value};

fn runtime() -> Runtime {
    let mut runtime = Runtime::new();
    for source in [
        include_str!("../../src/ServiceTalk.st"),
        include_str!("../../tests/fixtures/execution.st"),
        include_str!("../../tests/fixtures/exceptions.st"),
    ] {
        runtime.load_file(source).unwrap();
    }
    runtime
}

fn expect(runtime: &mut Runtime, source: &str, literal: &str) {
    let actual = runtime.eval(source).unwrap();
    let expected = runtime.eval(literal).unwrap();
    assert_eq!(
        runtime.value_json(&actual).unwrap(),
        runtime.value_json(&expected).unwrap(),
        "{source}"
    );
}

#[test]
fn handlers_return_alternative_values_and_abandon_the_protected_computation() {
    let mut runtime = runtime();
    expect(&mut runtime, "| ran value | ran := false. value := [ Error signal: 'stop'. ran := true ] on: Error do: [ :error | 42 ]. {value. ran}", "#(42 false)");
    expect(&mut runtime, "[ 7 ] on: Error do: [ 99 ]", "7");
    expect(&mut runtime, "[ Error signal ] on: Error do: [ 9 ]", "9");
}

#[test]
fn explicit_exception_types_and_instances_preserve_identity_and_message_text() {
    let mut runtime = runtime();
    expect(&mut runtime, "| exception | exception := STRemoteError new messageText: '日本語'. [ exception signal ] on: Exception do: [ :error | {error == exception. error class name. error messageText. error isKindOf: Error} ]", "{true. #STRemoteError. '日本語'. true}");
    expect(
        &mut runtime,
        "[ Error new signal: 'instance' ] on: Error do: [ :error | error messageText ]",
        "'instance'",
    );
    expect(
        &mut runtime,
        "[ Error signal ] on: Error do: [ :error | error messageText ]",
        "''",
    );
}

#[test]
fn nearest_matching_handler_and_pass_keep_protected_scopes_until_unwind() {
    let mut runtime = runtime();
    expect(&mut runtime, "| trace value | trace := ''. value := [ [ [ STRemoteError signal: 'x' ] ensure: [ trace := trace , 'C' ] ] on: STRemoteError do: [ :error | trace := trace , 'I'. error pass ] ] on: Error do: [ :error | trace := trace , 'O'. 5 ]. {value. trace}", "{5. 'IOC'}");
    expect(&mut runtime, "[ [ STStorageError signal: 'disk' ] on: STRemoteError do: [ 1 ] ] on: Error do: [ :error | error class name ]", "#STStorageError");
}

#[test]
fn handler_errors_skip_its_own_handler_and_skipped_inner_handlers() {
    let mut runtime = runtime();
    expect(&mut runtime, "[ [ [ Error signal: 'first' ] on: STStorageError do: [ 'wrong' ] ] on: Error do: [ :error | STStorageError signal: 'second' ] ] on: Error do: [ :error | error messageText ]", "'second'");
    expect(
        &mut runtime,
        "[ [ Error signal: 'first' ] on: Error do: [ :a :b | 1 ] ] on: Error do: [ :error | 8 ]",
        "8",
    );
    expect(&mut runtime, "[ :a | a ] on: Error do: [ :error | 6 ]", "6");
}

#[test]
fn ensure_runs_once_after_handler_and_during_nonlocal_handler_return() {
    let mut runtime = runtime();
    expect(&mut runtime, "| trace result | trace := ''. result := [ [ Error signal: 'x' ] ensure: [ trace := trace , 'C' ] ] on: Error do: [ :error | trace := trace , 'H'. 4 ]. {result. trace}", "{4. 'HC'}");
    expect(&mut runtime, "| object | object := STExecutionBase new. {object handlerReturn. object cleanupCount. object protectedReturn}", "#(31 1 33)");
}

#[test]
fn native_execution_faults_are_catchable_errors_before_cleanup() {
    let mut runtime = runtime();
    expect(&mut runtime, "| trace result | trace := ''. result := [ [ 1 // 0 ] ensure: [ trace := trace , 'C' ] ] on: Error do: [ :error | trace := trace , 'H'. error isKindOf: Error ]. {result. trace}", "{true. 'HC'}");
    for source in [
        "[ #(1) at: 2 ] on: Error do: [ :error | true ]",
        "[ Object new unknown ] on: Error do: [ :error | true ]",
        "[ [ :a | a ] value ] on: Error do: [ :error | true ]",
    ] {
        assert_eq!(runtime.eval(source).unwrap(), Value::Boolean(true));
    }
}

#[test]
fn unchanged_service_invoke_selects_success_validation_remote_and_storage_statuses() {
    let mut runtime = runtime();
    for (selector, result) in [
        ("happy", "{200. 7}"),
        ("local", "{422. 'Invalid request'}"),
        ("remote", "{502. 'Upstream offline'}"),
        ("storage", "{503. 'Storage unavailable'}"),
    ] {
        expect(&mut runtime, &format!("| service | service := STErrorServiceProbe new receiver: STFailureProbe new. service invoke: #{selector} arguments: #()"), result);
    }
    expect(&mut runtime, "| service | service := STErrorServiceProbe new receiver: STCounter new. service invoke: #add: arguments: #(-1)", "{422. 'Amount must be an integer from 0 to 1000000'}");
}

#[test]
fn unhandled_or_unmatched_errors_do_not_leave_handlers_installed() {
    let mut runtime = runtime();
    for source in [
        "Error signal: 'unhandled'",
        "[ Error signal: 'unmatched' ] on: STStorageError do: [ 1 ]",
        "[ Error signal: 'passed' ] on: Error do: [ :error | error pass ]",
        "[ Error signal: 'first' ] on: Error do: [ :error | Error signal: 'nested' ]",
    ] {
        assert!(runtime.eval(source).is_err());
        assert_eq!(
            runtime.eval("Error signal: 'after'").unwrap_err().0,
            "after"
        );
        expect(
            &mut runtime,
            "[ Error signal: 'next' ] on: Error do: [ 9 ]",
            "9",
        );
    }
}

#[test]
fn interpreter_limits_abort_instead_of_being_caught_by_application_handlers() {
    let mut runtime = Runtime::with_step_limit(150);
    assert!(runtime
        .eval("[ [ true ] whileTrue: [ ] ] on: Error do: [ 9 ]")
        .unwrap_err()
        .0
        .contains("step limit"));
    assert!(runtime.eval("Error signal: 'after'").is_err());
    expect(&mut runtime, "1 + 2", "3");
}

#[test]
fn local_error_example_reports_validation_pass_and_cleanup_order() {
    let mut runtime = runtime();
    expect(
        &mut runtime,
        include_str!("../../examples/errors-local.st"),
        "{'Quantity must be an integer from 1 to 1000000'. 'Offline'. 'IOC'}",
    );
}
