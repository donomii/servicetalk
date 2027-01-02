use smalltalk_rs::json::{self, Value as Json};
use smalltalk_rs::runtime::{Runtime, Value};

#[test]
fn parses_json_types_unicode_escapes_and_duplicate_members() {
    assert_eq!(
        json::parse(r#" {"x":[null,true,false,-12,"日\u672c\ud83d\ude00"],"x":3} "#).unwrap(),
        Json::Object(vec![
            (
                "x".into(),
                Json::Array(vec![
                    Json::Null,
                    Json::Boolean(true),
                    Json::Boolean(false),
                    Json::Integer(-12),
                    Json::String("日本😀".into())
                ])
            ),
            ("x".into(), Json::Integer(3)),
        ])
    );
    assert_eq!(
        json::parse(r#""\"\\\/\b\f\n\r\t\u0000""#).unwrap(),
        Json::String("\"\\/\u{8}\u{c}\n\r\t\0".into())
    );
}

#[test]
fn parses_numbers_without_losing_integer_precision_or_float_kind() {
    for (source, expected) in [
        ("9223372036854775807", i64::MAX),
        ("-9223372036854775808", i64::MIN),
        ("9007199254740993", 9007199254740993),
        ("-0", 0),
    ] {
        assert_eq!(json::parse(source).unwrap(), Json::Integer(expected));
    }
    for (source, expected) in [
        ("1e2", 100),
        ("1e-0", 1),
        ("100e-2", 1),
        ("10e-1", 1),
        ("-1E+2", -100),
        ("0e999999999999999999999999", 0),
        ("100000000000000000000e-20", 1),
    ] {
        assert_eq!(json::parse(source).unwrap(), Json::Integer(expected));
    }
    for source in ["1.0", "-0.0", "1.0e2", "1E-2", "5e-324"] {
        let value = json::parse(source).unwrap();
        assert!(matches!(value, Json::Float(_)));
        let encoded = json::stringify(&value).unwrap();
        let Json::Float(before) = value else {
            unreachable!()
        };
        let Json::Float(after) = json::parse(&encoded).unwrap() else {
            unreachable!()
        };
        assert_eq!(before.to_bits(), after.to_bits());
    }
    for source in ["9223372036854775808", "-9223372036854775809", "1e309"] {
        assert!(json::parse(source).is_err());
    }
}

#[test]
fn rejects_malformed_tokens_numbers_containers_controls_and_surrogates() {
    for source in [
        "",
        " ",
        "null true",
        "truex",
        "NULL",
        "NaN",
        "Infinity",
        "[1,]",
        "{\"x\":1,}",
        "{1:2}",
        "{\"x\" 1}",
        "[1 2]",
        "+1",
        "01",
        "-01",
        "-",
        "1.",
        ".1",
        "1e",
        "1e+",
        "1e-",
        "--1",
        "\u{feff}null",
        "\u{a0}null",
        "\"line\nfeed\"",
        r#""\q""#,
        r#""\ud800""#,
        r#""\udc00""#,
        r#""\ud800\u0001""#,
        r#""\u123""#,
        "\"unfinished",
    ] {
        assert!(json::parse(source).is_err(), "{source}");
    }
    assert_eq!(json::parse("\"日\" x").unwrap_err().offset, 6);
}

#[test]
fn encoder_escapes_controls_and_rejects_nonfinite_numbers_and_oversized_documents() {
    let value = Json::String("\0\n\r\t\u{8}\u{c}\"\\日本😀".into());
    assert_eq!(
        json::parse(&json::stringify(&value).unwrap()).unwrap(),
        value
    );
    for number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(json::stringify(&Json::Float(number)).is_err());
    }
    assert!(json::parse(&" ".repeat(json::MAX_BYTES + 1)).is_err());
    assert!(json::stringify(&Json::String("x".repeat(json::MAX_BYTES))).is_err());
}

#[test]
fn json_byte_limit_accepts_exact_size_and_counts_utf8_and_escapes() {
    // The quotes consume two bytes; UTF-8 and JSON escapes consume wire bytes,
    // not one byte per Smalltalk/Rust character.
    let payload_bytes = json::MAX_BYTES - 2;
    for (unit, encoded_bytes) in [("x", 1), ("\n", 2), ("日", 3), ("😀", 4)] {
        let text =
            unit.repeat(payload_bytes / encoded_bytes) + &"x".repeat(payload_bytes % encoded_bytes);
        let value = Json::String(text.clone());
        let encoded = json::stringify(&value).unwrap();
        assert_eq!(encoded.len(), json::MAX_BYTES, "{unit:?}");
        assert_eq!(json::parse(&encoded).unwrap(), value, "{unit:?}");

        let too_large = Json::String(text + "x");
        assert_eq!(
            json::stringify(&too_large).unwrap_err().message,
            "JSON byte limit exceeded",
            "{unit:?}"
        );
        let mut too_large_wire = encoded;
        too_large_wire.insert(too_large_wire.len() - 1, 'x');
        assert_eq!(too_large_wire.len(), json::MAX_BYTES + 1);
        assert_eq!(
            json::parse(&too_large_wire).unwrap_err().message,
            "JSON byte limit exceeded",
            "{unit:?}"
        );
    }
}

#[test]
fn parser_and_encoder_bound_nesting_and_node_count() {
    assert!(json::parse(&format!("{}0{}", "[".repeat(64), "]".repeat(64))).is_ok());
    let source = format!("{}0{}", "[".repeat(65), "]".repeat(65));
    assert!(json::parse(&source).is_err());
    let mut value = Json::Null;
    for _ in 0..65 {
        value = Json::Array(vec![value]);
    }
    assert!(json::stringify(&value).is_err());
    assert!(json::stringify(&Json::Array(vec![Json::Null; json::MAX_NODES])).is_err());
    let source = format!("[{}]", vec!["0"; json::MAX_NODES].join(","));
    assert!(json::parse(&source).is_err());
}

#[test]
fn runtime_encoding_bounds_intermediate_copies_of_repeated_strings() {
    let mut runtime = Runtime::new();
    let text = runtime
        .json_parse(&format!("\"{}\"", "x".repeat(1024 * 1024)))
        .unwrap();
    let array = runtime.eval("Array new: 8").unwrap();
    for index in 1..=8 {
        runtime
            .send_message(&array, "at:put:", &[Value::Integer(index), text.clone()])
            .unwrap();
    }
    assert!(runtime
        .json_stringify(&array)
        .unwrap_err()
        .0
        .contains("byte limit"));
    assert_eq!(runtime.json_stringify(&Value::Integer(7)).unwrap(), "7");
}

#[test]
fn json_objects_are_real_mutable_smalltalk_dictionaries_and_arrays() {
    let mut runtime = Runtime::new();
    let value = runtime.json_parse(r#"{"x":null,"a":[1,2],"x":7}"#).unwrap();
    assert_eq!(
        runtime.send_message(&value, "size", &[]).unwrap(),
        Value::Integer(2)
    );
    let key = runtime.eval("'a'").unwrap();
    let array = runtime.send_message(&value, "at:", &[key]).unwrap();
    runtime
        .send_message(&array, "at:put:", &[Value::Integer(1), Value::Integer(9)])
        .unwrap();
    let output = runtime.json_stringify(&value).unwrap();
    let parsed = json::parse(&output).unwrap();
    assert_eq!(
        parsed,
        Json::Object(vec![
            ("x".into(), Json::Integer(7)),
            (
                "a".into(),
                Json::Array(vec![Json::Integer(9), Json::Integer(2)])
            )
        ])
    );
}

#[test]
fn runtime_json_failures_are_catchable_and_do_not_poison_subsequent_work() {
    let mut runtime = Runtime::new();
    for source in ["[ STONJSON fromString: '{' ] on: Error do: [ true ]", "[ STONJSON toString: Object new ] on: Error do: [ true ]", "| a | a := Array new: 1. a at: 1 put: a. [ STONJSON toString: a ] on: Error do: [ true ]", "| d | d := Dictionary new. d at: 'cycle' put: d. [ STONJSON toString: d ] on: Error do: [ true ]"] {
        assert_eq!(runtime.eval(source).unwrap(), Value::Boolean(true), "{source}");
    }
    let shared = runtime.eval("| a | a := #(1). {a. a}").unwrap();
    assert!(runtime.json_stringify(&shared).is_err());
    let separate = runtime.eval("| a | a := #(1). {a. a copy}").unwrap();
    assert_eq!(runtime.json_stringify(&separate).unwrap(), "[[1],[1]]");
    let invalid = runtime.eval("Dictionary newFrom: {1 -> 2}").unwrap();
    assert!(runtime.json_stringify(&invalid).is_err());
    assert_eq!(runtime.json_stringify(&Value::Integer(3)).unwrap(), "3");
}

#[test]
fn finite_json_floats_retain_kind_and_compare_with_integers_without_rounding() {
    let mut runtime = Runtime::new();
    let float = runtime.json_parse("1.0").unwrap();
    assert_eq!(
        runtime.send_message(&float, "isInteger", &[]).unwrap(),
        Value::Boolean(false)
    );
    assert_eq!(
        runtime.send_message(&float, "isFloat", &[]).unwrap(),
        Value::Boolean(true)
    );
    assert_eq!(
        runtime
            .send_message(&float, "=", &[Value::Integer(1)])
            .unwrap(),
        Value::Boolean(true)
    );
    let large = runtime.json_parse("9007199254740992.0").unwrap();
    assert_eq!(
        runtime
            .send_message(&large, "=", &[Value::Integer(9007199254740993)])
            .unwrap(),
        Value::Boolean(false)
    );
    assert_eq!(runtime.json_stringify(&float).unwrap(), "1.0");
    let zero = runtime.json_parse("-0.0").unwrap();
    assert_eq!(runtime.json_stringify(&zero).unwrap(), "-0.0");
}

#[test]
fn unchanged_inventory_rejects_fractional_quantities_after_json_parsing() {
    let mut runtime = Runtime::new();
    runtime
        .load_file(include_str!("../../src/ServiceTalk.st"))
        .unwrap();
    let value = runtime.eval("[ STInventory new reserve: 'pen' quantity: (STONJSON fromString: '1.5') withId: 'fraction' ] on: Error do: [ :error | error messageText ]").unwrap();
    assert_eq!(
        runtime.json_stringify(&value).unwrap(),
        "\"Quantity must be an integer from 1 to 1000000\""
    );
    let value = runtime
        .eval("STONJSON fromString: (STONJSON toString: STInventory new catalog)")
        .unwrap();
    assert!(runtime
        .json_stringify(&value)
        .unwrap()
        .contains("\"notebook\""));
}
