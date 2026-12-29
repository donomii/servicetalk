use smalltalk_rs::{lex, Kind::*};

#[test]
fn messages_assignment_and_blocks() {
    let tokens = lex("| x | x:=2. ^ [ :n | x + n ] value: 3; yourself").unwrap();
    assert_eq!(
        tokens.iter().map(|t| t.kind).collect::<Vec<_>>(),
        vec![
            Binary,
            Identifier,
            Binary,
            Identifier,
            Assign,
            Integer,
            Punctuation,
            Punctuation,
            Punctuation,
            Punctuation,
            Identifier,
            Binary,
            Identifier,
            Binary,
            Identifier,
            Punctuation,
            Keyword,
            Integer,
            Punctuation,
            Identifier,
        ]
    );
    assert_eq!(tokens[4].text, ":=");
}

#[test]
fn literals_and_escaped_quotes() {
    let tokens =
        lex("'it''s 日本語' #foo #at:put: #'two words' #>= #(a add:) #[0 255] $λ -42").unwrap();
    assert_eq!(
        tokens.iter().map(|t| t.kind).collect::<Vec<_>>(),
        vec![
            String,
            Symbol,
            Symbol,
            Symbol,
            Symbol,
            LiteralArray,
            Identifier,
            Keyword,
            Punctuation,
            ByteArray,
            Integer,
            Integer,
            Punctuation,
            Character,
            Integer,
        ]
    );
    assert_eq!(tokens[0].text, "'it''s 日本語'");
    assert_eq!(tokens.last().unwrap().text, "-42");
}

#[test]
fn comments_whitespace_and_utf8_spans() {
    let source = "\"日本語 comment\"\r\n 'λ'\t42";
    let tokens = lex(source).unwrap();
    assert_eq!(tokens.len(), 2);
    for token in &tokens {
        assert_eq!(&source[token.span.clone()], token.text);
    }
    assert_eq!(tokens[0].span.start, source.find('\'').unwrap());
    assert!(lex(" \n\"only a comment\"").unwrap().is_empty());
}

#[test]
fn errors_are_located_and_do_not_panic() {
    for source in [
        "'unfinished",
        "\"unfinished",
        "$",
        "#",
        "#}",
        "`",
        "1.5",
        "16rFF",
        "1e3",
    ] {
        let error = lex(source).unwrap_err();
        assert_eq!(error.offset, 0, "{source}");
    }
    assert_eq!(lex("foo. 'unfinished").unwrap_err().offset, 5);
}

#[test]
fn punctuation_chunk_markers_and_unbounded_integer_text() {
    let tokens = lex("! ! := : ^ . ; ( ) [ ] { } -> ~= <= >= 9999999999999999999999999").unwrap();
    assert_eq!(tokens[0].kind, Binary);
    assert_eq!(tokens[2].kind, Assign);
    assert_eq!(tokens.last().unwrap().kind, Integer);
    assert_eq!(tokens.last().unwrap().text, "9999999999999999999999999");
}

#[test]
fn negative_numbers_and_statement_periods() {
    let tokens = lex("1-2. -3 + 4").unwrap();
    assert_eq!(
        tokens.iter().map(|t| t.text).collect::<Vec<_>>(),
        vec!["1", "-2", ".", "-3", "+", "4"]
    );
}
