//! Original recursive-descent parser for the Smalltalk subset used by ServiceTalk.

use crate::{lex, Kind, Token};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Literal {
    /// IEEE-754 bits for runtime inspection; float source syntax is still pending.
    FloatBits(u64),
    Integer(String),
    String(String),
    Symbol(String),
    Character(char),
    Boolean(bool),
    Nil,
    Array(Vec<Literal>),
    Bytes(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    Variable(String),
    Literal(Literal),
    Assign(String, Box<Expr>),
    Return(Box<Expr>),
    Send(Box<Expr>, Message),
    /// The receiver is evaluated once; every message uses the same receiver.
    Cascade(Box<Expr>, Vec<Message>),
    Block(Vec<String>, Sequence),
    Array(Vec<Expr>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub selector: String,
    pub arguments: Vec<Expr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sequence {
    pub temporaries: Vec<String>,
    pub statements: Vec<Expr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Method {
    pub selector: String,
    pub arguments: Vec<String>,
    pub body: Sequence,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Declaration {
    DoIt(Sequence),
    Methods {
        class_name: String,
        class_side: bool,
        category: String,
        methods: Vec<Method>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// Zero-based UTF-8 byte offset; for file-ins this refers to the decoded chunk.
    pub offset: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "byte {}: {}", self.offset, self.message)
    }
}

impl std::error::Error for ParseError {}

struct Parser<'a> {
    tokens: Vec<Token<'a>>,
    index: usize,
    end: usize,
    depth: usize,
}

fn quoted(text: &str) -> String {
    text[1..text.len() - 1].replace("''", "'")
}

fn decimal(text: &str) -> String {
    let digits = text.trim_start_matches('-').trim_start_matches('0');
    if digits.is_empty() {
        "0".into()
    } else if text.starts_with('-') {
        format!("-{digits}")
    } else {
        digits.into()
    }
}

impl<'a> Parser<'a> {
    fn new(source: &'a str) -> Result<Self, ParseError> {
        Ok(Self {
            tokens: lex(source).map_err(|e| ParseError {
                offset: e.offset,
                message: e.message.into(),
            })?,
            index: 0,
            end: source.len(),
            depth: 0,
        })
    }

    fn error(&self, message: &str) -> ParseError {
        ParseError {
            offset: self
                .tokens
                .get(self.index)
                .map_or(self.end, |t| t.span.start),
            message: message.into(),
        }
    }

    fn kind(&self, kind: Kind) -> bool {
        self.tokens.get(self.index).is_some_and(|t| t.kind == kind)
    }

    fn is(&self, text: &str) -> bool {
        self.tokens.get(self.index).is_some_and(|t| t.text == text)
    }

    fn take(&mut self, text: &str) -> bool {
        if text == "|" && self.is("||") {
            self.tokens[self.index].text = "|";
            self.tokens[self.index].span.start += 1;
            return true;
        }
        if self.is(text) {
            self.index += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, text: &str) -> Result<(), ParseError> {
        if self.take(text) {
            Ok(())
        } else {
            Err(self.error(&format!("expected {text}")))
        }
    }

    fn next(&mut self) -> Result<Token<'a>, ParseError> {
        let token = self
            .tokens
            .get(self.index)
            .ok_or_else(|| self.error("expected expression"))?
            .clone();
        self.index += 1;
        Ok(token)
    }

    fn name(&mut self) -> Result<String, ParseError> {
        if !self.kind(Kind::Identifier)
            || self
                .tokens
                .get(self.index)
                .is_some_and(|t| matches!(t.text, "nil" | "true" | "false"))
        {
            return Err(self.error("expected binding name"));
        }
        Ok(self.next()?.text.into())
    }

    fn names_until_bar(&mut self) -> Result<Vec<String>, ParseError> {
        let mut names = Vec::new();
        while !self.take("|") {
            let name = self.name()?;
            names.push(name);
        }
        Ok(names)
    }

    fn sequence(&mut self, closing: Option<&str>) -> Result<Sequence, ParseError> {
        let temporaries = if self.take("||") {
            Vec::new()
        } else if self.take("|") {
            self.names_until_bar()?
        } else {
            Vec::new()
        };
        let mut statements = Vec::new();
        while self.index < self.tokens.len() && !closing.is_some_and(|end| self.is(end)) {
            let returned = self.take("^");
            let expression = self.expression()?;
            statements.push(if returned {
                Expr::Return(Box::new(expression))
            } else {
                expression
            });
            let period = self.take(".");
            while self.take(".") {}
            if self.index == self.tokens.len() || closing.is_some_and(|end| self.is(end)) {
                break;
            }
            if !period {
                return Err(self.error("expected statement separator"));
            }
        }
        Ok(Sequence {
            temporaries,
            statements,
        })
    }

    fn expression(&mut self) -> Result<Expr, ParseError> {
        if self.depth >= 128 {
            return Err(self.error("syntax nesting limit exceeded"));
        }
        self.depth += 1;
        let result = self.expression_inner();
        self.depth -= 1;
        result
    }

    fn expression_inner(&mut self) -> Result<Expr, ParseError> {
        if self.kind(Kind::Identifier)
            && self
                .tokens
                .get(self.index + 1)
                .is_some_and(|t| t.kind == Kind::Assign)
        {
            let name = self.name()?;
            self.expect(":=")?;
            return Ok(Expr::Assign(name, Box::new(self.expression()?)));
        }
        let (expression, can_cascade) = self.keyword()?;
        if !self.take(";") {
            return Ok(expression);
        }
        if !can_cascade {
            return Err(self.error("cascade requires an initial message outside parentheses"));
        }
        // Cascades reuse the receiver of the last (outermost) initial send.
        let Expr::Send(receiver, first) = expression else {
            return Err(self.error("cascade requires an initial message"));
        };
        let mut messages = vec![first];
        loop {
            messages.push(self.cascade_message()?);
            if !self.take(";") {
                break;
            }
        }
        Ok(Expr::Cascade(receiver, messages))
    }

    fn send(receiver: Expr, selector: String, arguments: Vec<Expr>) -> Expr {
        Expr::Send(
            Box::new(receiver),
            Message {
                selector,
                arguments,
            },
        )
    }

    fn unary(&mut self) -> Result<(Expr, bool), ParseError> {
        let mut receiver = self.primary()?;
        let mut sent = false;
        while self.kind(Kind::Identifier) {
            let selector = self.next()?.text.into();
            receiver = Self::send(receiver, selector, vec![]);
            sent = true;
        }
        Ok((receiver, sent))
    }

    fn binary(&mut self) -> Result<(Expr, bool), ParseError> {
        let (mut receiver, mut sent) = self.unary()?;
        while self.kind(Kind::Binary)
            || (self.kind(Kind::Integer) && self.tokens[self.index].text.starts_with('-'))
        {
            let selector = if self.kind(Kind::Integer) {
                // In a message position a scanned negative integer starts a
                // subtraction send; its positive primary can take unary sends.
                let token = &mut self.tokens[self.index];
                token.text = &token.text[1..];
                token.span.start += 1;
                "-".into()
            } else {
                self.next()?.text.into()
            };
            let argument = self.unary()?.0;
            receiver = Self::send(receiver, selector, vec![argument]);
            sent = true;
        }
        Ok((receiver, sent))
    }

    fn keyword_message(&mut self) -> Result<Message, ParseError> {
        let mut selector = String::new();
        let mut arguments = Vec::new();
        while self.kind(Kind::Keyword) {
            selector.push_str(self.next()?.text);
            arguments.push(self.binary()?.0);
        }
        Ok(Message {
            selector,
            arguments,
        })
    }

    fn keyword(&mut self) -> Result<(Expr, bool), ParseError> {
        let (receiver, sent) = self.binary()?;
        if self.kind(Kind::Keyword) {
            Ok((
                Expr::Send(Box::new(receiver), self.keyword_message()?),
                true,
            ))
        } else {
            Ok((receiver, sent))
        }
    }

    fn cascade_message(&mut self) -> Result<Message, ParseError> {
        if self.kind(Kind::Identifier) {
            Ok(Message {
                selector: self.next()?.text.into(),
                arguments: vec![],
            })
        } else if self.kind(Kind::Binary) {
            let selector = self.next()?.text.into();
            Ok(Message {
                selector,
                arguments: vec![self.unary()?.0],
            })
        } else if self.kind(Kind::Keyword) {
            self.keyword_message()
        } else {
            Err(self.error("expected cascade message"))
        }
    }

    fn primary(&mut self) -> Result<Expr, ParseError> {
        if self.take("(") {
            let result = self.expression()?;
            self.expect(")")?;
            return Ok(result);
        }
        if self.take("[") {
            let mut arguments = Vec::new();
            while self.take(":") {
                let name = self.name()?;
                arguments.push(name);
            }
            if !arguments.is_empty() {
                self.expect("|")?;
            }
            let body = self.sequence(Some("]"))?;
            self.expect("]")?;
            return Ok(Expr::Block(arguments, body));
        }
        if self.take("{") {
            if self.is("|") || self.is("||") {
                return Err(self.error("dynamic array does not declare temporaries"));
            }
            let body = self.sequence(Some("}"))?;
            if !body.temporaries.is_empty() {
                return Err(self.error("dynamic array does not declare temporaries"));
            }
            self.expect("}")?;
            return Ok(Expr::Array(body.statements));
        }
        if self.kind(Kind::Identifier) && !self.is("nil") && !self.is("true") && !self.is("false") {
            return Ok(Expr::Variable(self.next()?.text.into()));
        }
        Ok(Expr::Literal(self.literal(false)?))
    }

    fn literal(&mut self, in_array: bool) -> Result<Literal, ParseError> {
        if self.depth >= 128 {
            return Err(self.error("syntax nesting limit exceeded"));
        }
        let token = self.next()?;
        Ok(match token.kind {
            Kind::Integer => Literal::Integer(decimal(token.text)),
            Kind::String => Literal::String(quoted(token.text)),
            Kind::Character => Literal::Character(token.text[1..].chars().next().unwrap()),
            Kind::Symbol => Literal::Symbol(if token.text.starts_with("#'") {
                quoted(&token.text[1..])
            } else {
                token.text[1..].into()
            }),
            Kind::Identifier if token.text == "nil" => Literal::Nil,
            Kind::Identifier if token.text == "true" || token.text == "false" => {
                Literal::Boolean(token.text == "true")
            }
            Kind::LiteralArray | Kind::ByteArray | Kind::Punctuation
                if token.text == "#(" || token.text == "#[" || (in_array && token.text == "(") =>
            {
                let bytes = token.kind == Kind::ByteArray;
                let end = if bytes { "]" } else { ")" };
                self.depth += 1;
                let mut values = Vec::new();
                while !self.take(end) {
                    values.push(self.literal(true)?);
                }
                self.depth -= 1;
                if bytes {
                    let mut result = Vec::new();
                    for value in values {
                        let Literal::Integer(text) = value else {
                            return Err(self.error("byte array requires integers"));
                        };
                        result.push(
                            text.parse::<u8>()
                                .map_err(|_| self.error("byte array value must be 0..255"))?,
                        );
                    }
                    Literal::Bytes(result)
                } else {
                    Literal::Array(values)
                }
            }
            Kind::Keyword if in_array => {
                let mut symbol = token.text.to_string();
                let mut end = token.span.end;
                while self.kind(Kind::Keyword) && self.tokens[self.index].span.start == end {
                    let next = self.next()?;
                    symbol.push_str(next.text);
                    end = next.span.end;
                }
                Literal::Symbol(symbol)
            }
            Kind::Identifier | Kind::Binary if in_array => Literal::Symbol(token.text.into()),
            _ => {
                return Err(ParseError {
                    offset: token.span.start,
                    message: "expected primary expression or literal".into(),
                })
            }
        })
    }

    fn finish(&self) -> Result<(), ParseError> {
        if self.index == self.tokens.len() {
            Ok(())
        } else {
            Err(self.error("unexpected trailing token"))
        }
    }
}

pub fn parse_script(source: &str) -> Result<Sequence, ParseError> {
    let mut parser = Parser::new(source)?;
    let body = parser.sequence(None)?;
    parser.finish()?;
    Ok(body)
}

pub fn parse_method(source: &str) -> Result<Method, ParseError> {
    let mut parser = Parser::new(source)?;
    let mut arguments = Vec::new();
    let mut selector = String::new();
    if parser.kind(Kind::Keyword) {
        while parser.kind(Kind::Keyword) {
            selector.push_str(parser.next()?.text);
            arguments.push(parser.name()?);
        }
    } else if parser.kind(Kind::Binary) {
        selector.push_str(parser.next()?.text);
        arguments.push(parser.name()?);
    } else if parser.kind(Kind::Identifier) {
        selector.push_str(parser.next()?.text);
    } else {
        return Err(parser.error("expected method signature"));
    }
    let body = parser.sequence(None)?;
    parser.finish()?;
    Ok(Method {
        selector,
        arguments,
        body,
    })
}

/// Traditional file-in chunks: `!` ends a chunk; `!!` represents a literal `!`.
/// Decode before lexing, including delimiters that occur inside string literals.
pub fn parse_file(source: &str) -> Result<Vec<Declaration>, ParseError> {
    let mut chunks = Vec::new();
    let mut chunk = String::new();
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '!' {
            if chars.peek() == Some(&'!') {
                chars.next();
                chunk.push('!');
            } else {
                chunks.push(std::mem::take(&mut chunk));
            }
        } else {
            chunk.push(c);
        }
    }
    if !chunk.trim().is_empty() {
        chunks.push(chunk);
    }
    let mut result = Vec::new();
    let mut section = false;
    let mut header = false;
    for chunk in chunks {
        if chunk.trim().is_empty() {
            if section {
                section = false;
            } else {
                header = true;
            }
            continue;
        }
        if header {
            let body = parse_script(&chunk)?;
            let [Expr::Send(receiver, message)] = body.statements.as_slice() else {
                return Err(ParseError {
                    offset: 0,
                    message: "expected methodsFor: section".into(),
                });
            };
            let [Expr::Literal(Literal::String(category))] = message.arguments.as_slice() else {
                return Err(ParseError {
                    offset: 0,
                    message: "expected method category string".into(),
                });
            };
            let (class_name, class_side) = match receiver.as_ref() {
                Expr::Variable(name) => (name.clone(), false),
                Expr::Send(receiver, message)
                    if message.selector == "class" && message.arguments.is_empty() =>
                {
                    let Expr::Variable(name) = receiver.as_ref() else {
                        return Err(ParseError {
                            offset: 0,
                            message: "expected class name".into(),
                        });
                    };
                    (name.clone(), true)
                }
                _ => {
                    return Err(ParseError {
                        offset: 0,
                        message: "expected class name".into(),
                    })
                }
            };
            if message.selector != "methodsFor:" || !body.temporaries.is_empty() {
                return Err(ParseError {
                    offset: 0,
                    message: "unsupported file-in section".into(),
                });
            }
            result.push(Declaration::Methods {
                class_name,
                class_side,
                category: category.clone(),
                methods: Vec::new(),
            });
            header = false;
            section = true;
        } else if section {
            if let Some(Declaration::Methods { methods, .. }) = result.last_mut() {
                methods.push(parse_method(&chunk)?);
            }
        } else {
            result.push(Declaration::DoIt(parse_script(&chunk)?));
        }
    }
    if header {
        return Err(ParseError {
            offset: source.len(),
            message: "missing file-in section header".into(),
        });
    }
    Ok(result)
}
