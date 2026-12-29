//! Original smalltalk-rs syntax, execution, and service data facilities.
//! Written for this project; uses only the Rust standard library.

pub mod cluster;
pub mod cluster_config;
pub mod http;
pub mod json;
pub mod parser;
pub mod paths;
mod platform;
pub mod runtime;
pub mod syntax_json;

use std::fmt;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Identifier,
    Keyword,
    Binary,
    Integer,
    String,
    Symbol,
    Character,
    Assign,
    LiteralArray,
    ByteArray,
    Punctuation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token<'a> {
    pub kind: Kind,
    /// Zero-based UTF-8 byte offsets; end is exclusive.
    pub span: Range<usize>,
    pub text: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub offset: usize,
    pub message: &'static str,
}

impl fmt::Display for LexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "byte {}: {}", self.offset, self.message)
    }
}

impl std::error::Error for LexError {}

struct Lexer<'a> {
    source: &'a str,
    offset: usize,
}

fn identifier_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn identifier_part(c: char) -> bool {
    identifier_start(c) || c.is_ascii_digit()
}

fn binary(c: char) -> bool {
    "+-*/\\~<>=@%|&?!,".contains(c)
}

impl Lexer<'_> {
    fn peek(&self) -> Option<char> {
        self.source[self.offset..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.offset += c.len_utf8();
        Some(c)
    }

    fn take_while(&mut self, predicate: impl Fn(char) -> bool) {
        while self.peek().is_some_and(&predicate) {
            self.bump();
        }
    }

    fn error(&self, start: usize, message: &'static str) -> LexError {
        LexError {
            offset: start,
            message,
        }
    }

    fn quoted(&mut self, start: usize) -> Result<(), LexError> {
        loop {
            match self.bump() {
                None => return Err(self.error(start, "unterminated string")),
                Some('\'') => {
                    if self.peek() != Some('\'') {
                        return Ok(());
                    }
                    self.bump(); // Two quotes encode one quote inside a string.
                }
                _ => {}
            }
        }
    }

    fn symbol(&mut self, start: usize) -> Result<Kind, LexError> {
        match self.bump() {
            Some('(') => Ok(Kind::LiteralArray),
            Some('[') => Ok(Kind::ByteArray),
            Some('\'') => {
                self.quoted(start)?;
                Ok(Kind::Symbol)
            }
            Some(c) if identifier_start(c) => {
                self.take_while(identifier_part);
                while self.peek() == Some(':') {
                    self.bump();
                    if self.peek().is_some_and(identifier_start) {
                        self.bump();
                        self.take_while(identifier_part);
                    } else {
                        break;
                    }
                }
                Ok(Kind::Symbol)
            }
            Some(c) if binary(c) => {
                self.take_while(binary);
                Ok(Kind::Symbol)
            }
            _ => Err(self.error(start, "expected symbol or literal array after #")),
        }
    }

    fn token(&mut self, start: usize, c: char) -> Result<Kind, LexError> {
        Ok(match c {
            '\'' => {
                self.quoted(start)?;
                Kind::String
            }
            '#' => return self.symbol(start),
            '$' => {
                self.bump()
                    .ok_or_else(|| self.error(start, "expected character after $"))?;
                Kind::Character
            }
            ':' if self.peek() == Some('=') => {
                self.bump();
                Kind::Assign
            }
            c if c.is_ascii_digit()
                || (c == '-' && self.peek().is_some_and(|n| n.is_ascii_digit())) =>
            {
                self.take_while(|n| n.is_ascii_digit());
                // Other number syntaxes will be added with their own semantic tests.
                if self.peek().is_some_and(identifier_start)
                    || (self.peek() == Some('.')
                        && self.source[self.offset + 1..].starts_with(|n: char| n.is_ascii_digit()))
                {
                    return Err(self.error(start, "only decimal integer literals are supported"));
                }
                Kind::Integer
            }
            c if identifier_start(c) => {
                self.take_while(identifier_part);
                if self.peek() == Some(':') && !self.source[self.offset..].starts_with(":=") {
                    self.bump();
                    Kind::Keyword
                } else {
                    Kind::Identifier
                }
            }
            c if binary(c) => {
                self.take_while(binary);
                Kind::Binary
            }
            '(' | ')' | '[' | ']' | '{' | '}' | '.' | ';' | ':' | '^' => Kind::Punctuation,
            _ => return Err(self.error(start, "unsupported source character")),
        })
    }
}

/// Tokenize the lexical subset used by the current ServiceTalk sources.
/// Comments and whitespace are omitted. Literal text is preserved, not evaluated.
/// File-in `!` separators are binary tokens here; chunk parsing is a later stage.
pub fn lex(source: &str) -> Result<Vec<Token<'_>>, LexError> {
    let mut lexer = Lexer { source, offset: 0 };
    let mut tokens = Vec::new();
    while let Some(c) = lexer.peek() {
        let start = lexer.offset;
        lexer.bump();
        if c.is_whitespace() {
            continue;
        }
        if c == '"' {
            loop {
                match lexer.bump() {
                    Some('"') => break,
                    None => return Err(lexer.error(start, "unterminated comment")),
                    _ => {}
                }
            }
            continue;
        }
        let kind = lexer.token(start, c)?;
        tokens.push(Token {
            kind,
            span: start..lexer.offset,
            text: &source[start..lexer.offset],
        });
    }
    Ok(tokens)
}
