use smalltalk_rs::runtime::{Runtime, Value};

fn inventory_runtime() -> Runtime {
    let mut runtime = Runtime::new();
    runtime
        .load_file(include_str!("../../src/ServiceTalk.st"))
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
fn embedded_core_bootstrap_does_not_consume_the_callers_execution_budget() {
    let mut runtime = Runtime::with_step_limit(0);
    assert!(runtime
        .eval("Dictionary new")
        .unwrap_err()
        .0
        .contains("step limit"));
    let mut runtime = Runtime::new();
    truth(&mut runtime, "Dictionary new isEmpty");
    truth(&mut runtime, "('x' -> 2) value = 2");
}

#[test]
fn dictionaries_use_equal_keys_replace_values_and_distinguish_absence_from_nil() {
    let mut runtime = Runtime::new();
    truth(&mut runtime, "| d called | d := Dictionary newFrom: {'x' -> 1. 'x' -> nil}. called := false. (d at: #x ifAbsent: [ called := true ]). (d size = 1) and: [ (d includesKey: #x) and: [ called not and: [ (d at: 'missing' ifAbsent: [ 7 ]) = 7 ] ] ]");
    truth(
        &mut runtime,
        "| d | d := Dictionary newFrom: {#(1 2) -> 3}. (d at: {1. 2}) = 3",
    );
    assert!(runtime.eval("Dictionary new at: 'missing'").is_err());
}

#[test]
fn dictionary_copies_own_associations_but_share_nested_values() {
    let mut runtime = Runtime::new();
    truth(&mut runtime, "| a b | a := Dictionary newFrom: {'x' -> 1}. b := a copy. b at: 'x' put: 2; at: 'y' put: 3. (a size = 1) and: [ (a at: 'x') = 1 and: [ (b at: 'x') = 2 ] ]");
    truth(&mut runtime, "| a b | a := Dictionary newFrom: {'x' -> {1}}. b := a copy. (b at: 'x') at: 1 put: 9. ((a at: 'x') at: 1) = 9");
    truth(&mut runtime, "| a b | a := Dictionary newFrom: {'x' -> nil. 'y' -> 2}. b := Dictionary newFrom: {'y' -> 2. 'x' -> nil}. (a = b) and: [ (a ~= b) not and: [ a ~= (Dictionary newFrom: {'x' -> nil. 'z' -> 2}) ] ]");
}

#[test]
fn sorting_is_stable_for_equal_keys_supports_blocks_and_preserves_input() {
    let mut runtime = Runtime::new();
    truth(&mut runtime, "| a sorted | a := {3. 1. 2}. sorted := a sorted. (sorted = #(1 2 3)) and: [ a = #(3 1 2) and: [ (a == sorted) not ] ]");
    truth(
        &mut runtime,
        "(#(1 3 2) sorted: [ :a :b | a >= b ]) = #(3 2 1)",
    );
    truth(&mut runtime, "| a b sorted | a := 1 -> 'first'. b := 1 -> 'second'. sorted := {a. b} sorted: [ :x :y | x key <= y key ]. ((sorted at: 1) == a) and: [ (sorted at: 2) == b ]");
    truth(&mut runtime, "#() sorted = #()");
}

#[test]
fn unchanged_inventory_deduplicates_and_protects_catalog_and_receipt_state() {
    let mut runtime = inventory_runtime();
    truth(&mut runtime, "| inventory first repeat receipt catalog | inventory := STInventory new. first := inventory reserve: 'notebook' quantity: 2 withId: 'ok'. repeat := inventory reserve: 'notebook' quantity: 2 withId: 'ok'. receipt := inventory reservation: 'ok'. receipt at: 'quantity' put: 99. catalog := inventory catalog. (catalog at: 1) at: 'available' put: 0. (first = repeat) and: [ ((inventory catalog at: 1) at: 'available') = 8 and: [ ((inventory reservation: 'ok') at: 'quantity') = 2 and: [ (inventory reservation: 'unknown') isNil ] ] ]");
    truth(&mut runtime, "| inventory | inventory := STInventory new. inventory reserve: 'pen' quantity: 26 withId: 'rejected'. inventory reserve: 'pen' quantity: 2 withId: 'ok'. ((inventory reserve: 'pen' quantity: 26 withId: 'rejected') at: 'status') = 'outOfStock' and: [ ((inventory catalog at: 2) at: 'available') = 23 ]");
}

#[test]
fn inventory_failures_leave_stock_and_existing_receipts_unchanged() {
    let mut runtime = inventory_runtime();
    let inventory = runtime.eval("STInventory new").unwrap();
    // Build literal argument values through the same interpreter used by clients.
    let pen = runtime.eval("'pen'").unwrap();
    let notebook = runtime.eval("'notebook'").unwrap();
    let id = runtime.eval("'id'").unwrap();
    let receipt = runtime
        .send_message(
            &inventory,
            "reserve:quantity:withId:",
            &[pen.clone(), Value::Integer(2), id.clone()],
        )
        .unwrap();
    for (sku, quantity, key) in [
        (pen.clone(), Value::Integer(3), id.clone()),
        (notebook, Value::Integer(2), id.clone()),
        (pen.clone(), Value::Integer(-1), id.clone()),
        (pen.clone(), Value::Boolean(true), id.clone()),
        (pen.clone(), Value::Integer(1_000_001), id.clone()),
        (Value::Integer(1), Value::Integer(1), id.clone()),
        (pen.clone(), Value::Integer(1), runtime.eval("''").unwrap()),
        (
            pen,
            Value::Integer(1),
            runtime.eval(&format!("'{}'", "x".repeat(101))).unwrap(),
        ),
    ] {
        assert!(runtime
            .send_message(
                &inventory,
                "reserve:quantity:withId:",
                &[sku, quantity, key]
            )
            .is_err());
    }
    let lookup = runtime
        .send_message(&inventory, "reservation:", &[id])
        .unwrap();
    assert_eq!(
        runtime.send_message(&lookup, "=", &[receipt]).unwrap(),
        Value::Boolean(true)
    );
    let catalog = runtime.send_message(&inventory, "catalog", &[]).unwrap();
    let pen = runtime
        .send_message(&catalog, "at:", &[Value::Integer(2)])
        .unwrap();
    let key = runtime.eval("'available'").unwrap();
    assert_eq!(
        runtime.send_message(&pen, "at:", &[key]).unwrap(),
        Value::Integer(23)
    );
}

#[test]
fn inventory_example_has_explicit_expected_outcomes_without_external_runtime() {
    let mut runtime = inventory_runtime();
    let result = runtime
        .eval(include_str!("../../examples/inventory-local.st"))
        .unwrap();
    let expected = runtime.eval("{ { {'notebook'. 10}. {'pen'. 25} }. 'reserved'. true. 'outOfStock'. { {'notebook'. 8}. {'pen'. 25} }. nil }").unwrap();
    assert_eq!(
        runtime.value_json(&result).unwrap(),
        runtime.value_json(&expected).unwrap()
    );
}
