use smalltalk_rs::runtime::{Runtime, Value};

const SERVICES: &str = include_str!("../../src/ServiceTalk.st");
const OBJECTS: &str = include_str!("../../tests/fixtures/execution.st");

fn runtime() -> Runtime {
    let mut runtime = Runtime::new();
    runtime.load_file(SERVICES).unwrap();
    runtime.load_file(OBJECTS).unwrap();
    runtime
}

fn integer(runtime: &mut Runtime, source: &str, expected: i64) {
    assert_eq!(
        runtime.eval(source).unwrap(),
        Value::Integer(expected),
        "{source}"
    );
}

#[test]
fn executes_unchanged_counter_methods_and_keeps_instances_independent() {
    let mut runtime = runtime();
    let a = runtime.eval("STCounter new").unwrap();
    let b = runtime.eval("STCounter new").unwrap();
    assert_eq!(
        runtime.send_message(&a, "value", &[]).unwrap(),
        Value::Integer(0)
    );
    assert_eq!(
        runtime
            .send_message(&a, "add:", &[Value::Integer(3)])
            .unwrap(),
        Value::Integer(3)
    );
    assert_eq!(
        runtime
            .send_message(&a, "add:", &[Value::Integer(4)])
            .unwrap(),
        Value::Integer(7)
    );
    assert_eq!(
        runtime.send_message(&b, "value", &[]).unwrap(),
        Value::Integer(0)
    );
    for bad in [
        Value::Integer(-1),
        Value::Integer(1_000_001),
        Value::Boolean(true),
    ] {
        assert!(runtime.send_message(&a, "add:", &[bad]).is_err());
        assert_eq!(
            runtime.send_message(&a, "value", &[]).unwrap(),
            Value::Integer(7)
        );
    }
}

#[test]
fn closures_capture_cells_and_keep_independent_escaped_scopes() {
    let mut runtime = runtime();
    integer(&mut runtime, "| a b | a := STExecutionBase new makeCounter. b := STExecutionBase new makeCounter. a value: 2. b value: 10. a value: 3", 5);
    integer(&mut runtime, "| object block | object := STExecutionBase new. block := object makeSlotCounter. block value: 3. block value: 4. object value", 7);
    integer(&mut runtime, "| make a b | make := [ :start | [ :delta | start + delta ] ]. a := make value: 10. b := make value: 20. (a value: 2) + (b value: 3)", 35);
}

#[test]
fn inherited_methods_slots_class_side_methods_and_lexical_super() {
    let mut runtime = runtime();
    integer(&mut runtime, "STExecutionLeaf number", 6);
    integer(
        &mut runtime,
        "| object | object := STExecutionLeaf new. object add: 3. object value",
        7,
    );
    integer(&mut runtime, "STExecutionLeaf new extra", 10);
    integer(
        &mut runtime,
        "| block | block := STExecutionLeaf new makeSuperReader. block value",
        0,
    );
}

#[test]
fn method_default_return_is_receiver_and_explicit_return_is_value() {
    let mut runtime = runtime();
    let object = runtime.eval("STExecutionBase new").unwrap();
    assert_eq!(
        runtime
            .send_message(&object, "setWithoutReturn:", &[Value::Integer(5)])
            .unwrap(),
        object
    );
    assert_eq!(
        runtime.send_message(&object, "value", &[]).unwrap(),
        Value::Integer(5)
    );
    integer(&mut runtime, "STExecutionBase new earlyReturn", 17);
}

#[test]
fn nonlocal_return_runs_ensure_cleanup_and_inactive_home_is_rejected() {
    let mut runtime = runtime();
    let object = runtime.eval("STExecutionBase new").unwrap();
    assert_eq!(
        runtime.send_message(&object, "cleanupReturn", &[]).unwrap(),
        Value::Integer(23)
    );
    assert_eq!(
        runtime.send_message(&object, "cleanupCount", &[]).unwrap(),
        Value::Integer(1)
    );
    assert!(runtime
        .send_message(&object, "cleanupFailure", &[])
        .unwrap_err()
        .0
        .contains("Expected failure"));
    assert_eq!(
        runtime.send_message(&object, "cleanupCount", &[]).unwrap(),
        Value::Integer(2)
    );
    assert!(runtime
        .eval("STExecutionBase new escape value")
        .unwrap_err()
        .0
        .contains("BlockCannotReturn"));
    integer(&mut runtime, "1 + 2", 3);
}

#[test]
fn boolean_controls_loops_and_nil_controls_are_lazy() {
    let mut runtime = runtime();
    integer(&mut runtime, "| n | n := 0. false and: [ n := 1 ]. true or: [ n := 2 ]. true ifFalse: [ n := 3 ]. nil ifNotNil: [ n := 4 ]. n", 0);
    integer(&mut runtime, "| n | n := 0. [ n < 4 ] whileTrue: [ n := n + 1 ]. 3 timesRepeat: [ n := n + 2 ]. 1 to: 3 do: [ :i | n := n + i ]. n", 16);
    integer(&mut runtime, "3 ifNotNil: [ :value | value + 2 ]", 5);
    assert!(runtime.eval("nil ifNil: [ :x | x ]").is_err());
}

#[test]
fn cascades_evaluate_receiver_once_and_send_in_order() {
    let mut runtime = runtime();
    integer(&mut runtime, "| calls object | calls := 0. object := STExecutionBase new. [ calls := calls + 1. object ] value add: 2; add: 3; value. (calls * 10) + object value", 15);
}

#[test]
fn dynamic_dispatch_perform_and_does_not_understand_preserve_arguments() {
    let mut runtime = runtime();
    for (source, expected) in [
        ("#'' numArgs", -1),
        ("'' asSymbol numArgs", -1),
        ("#value numArgs", 0),
        ("#+ numArgs", 1),
        ("#at:put: numArgs", 2),
    ] {
        integer(&mut runtime, source, expected);
    }
    integer(
        &mut runtime,
        "STCounter new perform: #add: withArguments: #(4)",
        4,
    );
    let value = runtime.eval("STExecutionProxy new unknown: 7").unwrap();
    assert_eq!(
        runtime.value_json(&value).unwrap(),
        "[\"literal-array\",[[\"symbol\",\"unknown:\"],[\"literal-array\",[[\"integer\",\"7\"]]]]]"
    );
    assert!(runtime
        .eval("Object new unknown")
        .unwrap_err()
        .0
        .contains("MessageNotUnderstood"));
}

#[test]
fn literal_identity_readonly_arrays_and_mutable_copies() {
    let mut runtime = runtime();
    assert_eq!(
        runtime
            .eval("| object | object := STExecutionBase new. object literal == object literal")
            .unwrap(),
        Value::Boolean(true)
    );
    assert!(runtime
        .eval("#(1 2) at: 1 put: 9")
        .unwrap_err()
        .0
        .contains("ModificationForbidden"));
    integer(
        &mut runtime,
        "| a b | a := #(1 2). b := a copy. b at: 1 put: 9. (a at: 1) + (b at: 1)",
        10,
    );
    assert_eq!(
        runtime.eval("#(1 2) = {1. 2}").unwrap(),
        Value::Boolean(true)
    );
    assert_eq!(
        runtime.eval("#(1 2) == {1. 2}").unwrap(),
        Value::Boolean(false)
    );
    assert_eq!(runtime.eval("'a' == 'a'").unwrap(), Value::Boolean(true));
    assert_eq!(
        runtime
            .eval("{STExecutionDerived new} = {STExecutionDerived new}")
            .unwrap(),
        Value::Boolean(true)
    );
    integer(
        &mut runtime,
        "| a sum | a := {1. 2}. sum := 0. a do: [ :n | a at: 2 put: 3. sum := sum + n ]. sum",
        4,
    );
}

#[test]
fn unicode_strings_one_based_arrays_and_checked_arithmetic() {
    let mut runtime = runtime();
    integer(&mut runtime, "'日本語' size", 3);
    assert_eq!(
        runtime.eval("'日本語' at: 2").unwrap(),
        Value::Character('本')
    );
    integer(&mut runtime, "-7 // 3", -3);
    integer(&mut runtime, "7 // -3", -3);
    integer(&mut runtime, "-7 \\\\ 3", 2);
    integer(&mut runtime, "7 \\\\ -3", -2);
    for source in [
        "1 // 0",
        "9223372036854775807 + 1",
        "99999999999999999999999999",
        "#(1) at: 0",
        "#(1) at: 2",
    ] {
        assert!(runtime.eval(source).is_err(), "{source}");
    }
}

#[test]
fn invalid_bindings_and_argument_counts_fail_without_panics() {
    let mut runtime = runtime();
    for source in [
        "| x x | x",
        "[ :x :x | x ]",
        "self := 3",
        "[ :x | x := 2 ] value: 1",
        "x := 2",
        "[ :x | x ] value",
        "STCounter new add: 1 with: 2",
    ] {
        assert!(runtime.eval(source).is_err(), "{source}");
    }
    integer(&mut runtime, "STCounter new add: 2", 2);
}

#[test]
fn execution_limits_stop_infinite_work_and_runtime_can_be_reused() {
    let mut runtime = Runtime::with_step_limit(100);
    assert!(runtime
        .eval("[ true ] whileTrue: [ ]")
        .unwrap_err()
        .0
        .contains("step limit"));
    integer(&mut runtime, "1 + 2", 3);
    let mut runtime = Runtime::new();
    runtime.load_file(OBJECTS).unwrap();
    assert!(runtime
        .eval("STExecutionBase new recurse")
        .unwrap_err()
        .0
        .contains("nesting limit"));
    integer(&mut runtime, "2 + 3", 5);
}

#[test]
fn result_encoding_rejects_cycles_instead_of_recursing_forever() {
    let mut runtime = runtime();
    let cycle = runtime
        .eval("| a | a := Array new: 1. a at: 1 put: a. a")
        .unwrap();
    assert!(runtime.value_json(&cycle).unwrap_err().0.contains("cyclic"));
}

#[test]
fn checked_in_local_counter_example_returns_zero_six_six() {
    let mut runtime = runtime();
    let value = runtime
        .eval(include_str!("../../examples/counter-local.st"))
        .unwrap();
    assert_eq!(
        runtime.value_json(&value).unwrap(),
        "[\"literal-array\",[[\"integer\",\"0\"],[\"integer\",\"6\"],[\"integer\",\"6\"]]]"
    );
}
