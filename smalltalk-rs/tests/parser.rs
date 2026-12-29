use smalltalk_rs::parser::{
    parse_file, parse_method, parse_script, Declaration, Expr, Literal, Message,
};

fn variable(name: &str) -> Expr {
    Expr::Variable(name.into())
}
fn integer(n: &str) -> Expr {
    Expr::Literal(Literal::Integer(n.into()))
}
fn send(receiver: Expr, selector: &str, arguments: Vec<Expr>) -> Expr {
    Expr::Send(
        Box::new(receiver),
        Message {
            selector: selector.into(),
            arguments,
        },
    )
}

#[test]
fn unary_binary_and_keyword_precedence_and_left_associativity() {
    let tree = parse_script("receiver size + 2 * 3 max: other value + 4").unwrap();
    assert_eq!(
        tree.statements,
        vec![send(
            send(
                send(
                    send(variable("receiver"), "size", vec![]),
                    "+",
                    vec![integer("2")]
                ),
                "*",
                vec![integer("3")]
            ),
            "max:",
            vec![send(
                send(variable("other"), "value", vec![]),
                "+",
                vec![integer("4")]
            )],
        )]
    );
    assert_eq!(
        parse_script("1 + (2 * 3)").unwrap().statements,
        vec![send(
            integer("1"),
            "+",
            vec![send(integer("2"), "*", vec![integer("3")])]
        )]
    );
}

#[test]
fn assignment_is_right_associative_and_return_is_explicit() {
    let tree = parse_script("| a b | a := b := 2. ^ a").unwrap();
    assert_eq!(tree.temporaries, ["a", "b"]);
    assert_eq!(
        tree.statements,
        vec![
            Expr::Assign(
                "a".into(),
                Box::new(Expr::Assign("b".into(), Box::new(integer("2"))))
            ),
            Expr::Return(Box::new(variable("a"))),
        ]
    );
}

#[test]
fn cascade_has_one_shared_receiver_and_retains_initial_message_chain() {
    let tree = parse_script("Dictionary new at: 'a' put: 1; yourself").unwrap();
    let Expr::Cascade(receiver, messages) = &tree.statements[0] else {
        panic!("expected cascade")
    };
    assert_eq!(**receiver, send(variable("Dictionary"), "new", vec![]));
    assert_eq!(messages[0].selector, "at:put:");
    assert_eq!(messages[0].arguments.len(), 2);
    assert_eq!(
        messages[1],
        Message {
            selector: "yourself".into(),
            arguments: vec![]
        }
    );
    assert!(parse_script("receiver; yourself").is_err());
    assert!(parse_script("receiver first; second third").is_err());
    assert!(parse_script("(receiver first); second").is_err());
}

#[test]
fn block_arguments_temporaries_nested_return_and_empty_forms() {
    let tree = parse_script("[:a :b|| temp | temp := a + b. [ ^ temp ]]").unwrap();
    let Expr::Block(arguments, body) = &tree.statements[0] else {
        panic!("expected block")
    };
    assert_eq!(arguments, &["a", "b"]);
    assert_eq!(body.temporaries, ["temp"]);
    let Expr::Block(_, nested) = &body.statements[1] else {
        panic!("expected nested block")
    };
    assert_eq!(
        nested.statements,
        vec![Expr::Return(Box::new(variable("temp")))]
    );
    for source in ["[]", "[||]", "[ :x | ]", "[ | | ]"] {
        assert!(parse_script(source).is_ok(), "{source}");
    }
}

#[test]
fn literals_are_decoded_and_byte_arrays_checked() {
    let tree = parse_script("#('it''s' #at:put: at:put: at: put: (nil true false) $λ) . #[0 255]")
        .unwrap();
    assert_eq!(
        tree.statements[0],
        Expr::Literal(Literal::Array(vec![
            Literal::String("it's".into()),
            Literal::Symbol("at:put:".into()),
            Literal::Symbol("at:put:".into()),
            Literal::Symbol("at:".into()),
            Literal::Symbol("put:".into()),
            Literal::Array(vec![
                Literal::Nil,
                Literal::Boolean(true),
                Literal::Boolean(false)
            ]),
            Literal::Character('λ'),
        ]))
    );
    assert_eq!(
        tree.statements[1],
        Expr::Literal(Literal::Bytes(vec![0, 255]))
    );
    for source in ["#[256]", "#[-1]", "#[x]", "#[1", "#(a", "#(a. b)"] {
        assert!(parse_script(source).is_err(), "{source}");
    }
}

#[test]
fn dynamic_arrays_preserve_expression_order_and_empty_arrays() {
    let tree = parse_script("{1 + 2. self value. 'k' -> 4.}").unwrap();
    assert_eq!(
        tree.statements,
        vec![Expr::Array(vec![
            send(integer("1"), "+", vec![integer("2")]),
            send(variable("self"), "value", vec![]),
            send(
                Expr::Literal(Literal::String("k".into())),
                "->",
                vec![integer("4")]
            ),
        ])]
    );
    assert_eq!(
        parse_script("{}").unwrap().statements,
        vec![Expr::Array(vec![])]
    );
    for source in ["{| t | t}", "{||}", "{1;2}", "{1"] {
        assert!(parse_script(source).is_err(), "{source}");
    }
}

#[test]
fn method_signatures_cover_unary_binary_and_keyword_selectors() {
    let method = parse_method("at: key put: value | previous | ^ value").unwrap();
    assert_eq!(method.selector, "at:put:");
    assert_eq!(method.arguments, ["key", "value"]);
    assert_eq!(method.body.temporaries, ["previous"]);
    let method = parse_method("+ other ^ other").unwrap();
    assert_eq!(
        (method.selector.as_str(), method.arguments.as_slice()),
        ("+", &["other".into()][..])
    );
    assert_eq!(parse_method("empty").unwrap().body.statements, vec![]);
    for source in ["", "at:", "+", "value <primitive: 1>"] {
        assert!(parse_method(source).is_err(), "{source}");
    }
}

#[test]
fn file_in_preserves_class_side_category_methods_and_doit_order() {
    let file = parse_file("Object subclass: #Example!\n!Example class methodsFor: 'testing'!\nvalue ^ 'hi!!'\n!\nother ^ 2\n! !\n42!").unwrap();
    assert_eq!(file.len(), 3);
    assert!(matches!(file[0], Declaration::DoIt(_)));
    let Declaration::Methods {
        class_name,
        class_side,
        category,
        methods,
    } = &file[1]
    else {
        panic!("expected section")
    };
    assert_eq!(
        (class_name.as_str(), *class_side, category.as_str()),
        ("Example", true, "testing")
    );
    assert_eq!(
        methods
            .iter()
            .map(|m| m.selector.as_str())
            .collect::<Vec<_>>(),
        ["value", "other"]
    );
    assert_eq!(
        methods[0].body.statements,
        vec![Expr::Return(Box::new(Expr::Literal(Literal::String(
            "hi!".into()
        ))))]
    );
    let Declaration::DoIt(body) = &file[2] else {
        panic!("expected doit")
    };
    assert_eq!(body.statements, [integer("42")]);
}

#[test]
fn malformed_file_in_headers_are_explicit_errors() {
    for source in [
        "!",
        "!42!",
        "!Example methodsFor: 3!",
        "!Example comment: 'x'!",
        "!Example class class methodsFor: 'x'!",
    ] {
        assert!(parse_file(source).is_err(), "{source}");
    }
}

#[test]
fn malformed_syntax_has_utf8_byte_locations() {
    for source in [
        "1 +",
        "foo at:",
        "[:x x]",
        "(1",
        "x :=",
        "nil := 1",
        "foo bar := 2",
        "^",
        "(1. 2)",
        "| temp 1 |",
    ] {
        let error = parse_script(source).unwrap_err();
        assert!(error.offset <= source.len(), "{source}");
        assert!(source.is_char_boundary(error.offset), "{source}");
    }
    let source = "'日本語'. foo at:";
    assert_eq!(parse_script(source).unwrap_err().offset, source.len());
}

#[test]
fn syntax_and_semantic_validation_are_separate() {
    // These trees match Pharo's parser, though a later semantic checker can reject
    // duplicate bindings, pseudo-variable writes, or report unreachable code.
    for source in [
        "| a a | a",
        "[ :a :a | a ]",
        "self := 1",
        "^ 1. 2",
        "1..2",
        "{^ 1}",
    ] {
        assert!(parse_script(source).is_ok(), "{source}");
    }
}

#[test]
fn subtraction_without_spaces_and_integer_text_are_normalized() {
    assert_eq!(
        parse_script("1-2 abs").unwrap().statements,
        vec![send(
            integer("1"),
            "-",
            vec![send(integer("2"), "abs", vec![])]
        )]
    );
    assert_eq!(
        parse_script("-000. 000123").unwrap().statements,
        vec![integer("0"), integer("123")]
    );
    assert_eq!(
        parse_script("999999999999999999999999999999")
            .unwrap()
            .statements,
        vec![integer("999999999999999999999999999999")]
    );
}

#[test]
fn deep_syntax_returns_an_error_instead_of_recursing_without_limit() {
    for source in [
        format!("{}1{}", "(".repeat(256), ")".repeat(256)),
        format!("#({}1{})", "(".repeat(256), ")".repeat(256)),
    ] {
        assert!(parse_script(&source)
            .unwrap_err()
            .message
            .contains("nesting limit"));
    }
}

#[test]
fn syntax_json_escapes_text_and_preserves_unicode() {
    let tree = parse_script("'日本語\n\t\\\"'").unwrap();
    assert_eq!(
        tree.to_json(),
        "[\"sequence\",[],[[\"string\",\"日本語\\n\\t\\\\\\\"\"]]]"
    );
}
