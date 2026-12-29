//! Original JSON syntax/encoding, using only std. Behavioral specification:
//! https://www.rfc-editor.org/rfc/rfc8259 (no implementation code copied).

use std::fmt;

pub const MAX_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_DEPTH: usize = 64;
pub const MAX_NODES: usize = 100_000;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Boolean(bool),
    Integer(i64),
    Float(f64),
    String(String),
    Array(Vec<Value>),
    // Preserve members while parsing; the runtime applies last-member-wins.
    Object(Vec<(String, Value)>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub offset: usize,
    pub message: &'static str,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "JSON byte {}: {}", self.offset, self.message)
    }
}
impl std::error::Error for Error {}

struct Reader<'a> {
    source: &'a str,
    offset: usize,
    nodes: usize,
    float_exponents: bool,
}

impl Reader<'_> {
    fn error(&self, message: &'static str) -> Error {
        Error {
            offset: self.offset,
            message,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.source.as_bytes().get(self.offset).copied()
    }

    fn whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.offset += 1;
        }
    }

    fn take(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.offset += 1;
            true
        } else {
            false
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, Error> {
        self.whitespace();
        self.nodes += 1;
        if depth > MAX_DEPTH || self.nodes > MAX_NODES {
            return Err(self.error("JSON nesting or node limit exceeded"));
        }
        match self.peek() {
            Some(b'n') => {
                self.word("null")?;
                Ok(Value::Null)
            }
            Some(b't') => {
                self.word("true")?;
                Ok(Value::Boolean(true))
            }
            Some(b'f') => {
                self.word("false")?;
                Ok(Value::Boolean(false))
            }
            Some(b'"') => Ok(Value::String(self.string()?)),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b'[') => {
                self.offset += 1;
                self.whitespace();
                let mut values = Vec::new();
                if self.take(b']') {
                    return Ok(Value::Array(values));
                }
                loop {
                    values.push(self.value(depth + 1)?);
                    self.whitespace();
                    if self.take(b']') {
                        break;
                    }
                    if !self.take(b',') {
                        return Err(self.error("Expected ',' or ']'"));
                    }
                }
                Ok(Value::Array(values))
            }
            Some(b'{') => {
                self.offset += 1;
                self.whitespace();
                let mut values = Vec::new();
                if self.take(b'}') {
                    return Ok(Value::Object(values));
                }
                loop {
                    self.whitespace();
                    let key = self.string()?;
                    self.whitespace();
                    if !self.take(b':') {
                        return Err(self.error("Expected ':'"));
                    }
                    values.push((key, self.value(depth + 1)?));
                    self.whitespace();
                    if self.take(b'}') {
                        break;
                    }
                    if !self.take(b',') {
                        return Err(self.error("Expected ',' or '}'"));
                    }
                }
                Ok(Value::Object(values))
            }
            _ => Err(self.error("Expected JSON value")),
        }
    }

    fn word(&mut self, word: &str) -> Result<(), Error> {
        if !self.source[self.offset..].starts_with(word) {
            return Err(self.error("Invalid JSON keyword"));
        }
        self.offset += word.len();
        Ok(())
    }

    fn hex4(&mut self) -> Result<u32, Error> {
        let mut value = 0;
        for _ in 0..4 {
            let digit = match self.peek() {
                Some(b'0'..=b'9') => self.peek().unwrap() - b'0',
                Some(b'a'..=b'f') => self.peek().unwrap() - b'a' + 10,
                Some(b'A'..=b'F') => self.peek().unwrap() - b'A' + 10,
                _ => return Err(self.error("Expected four hexadecimal digits")),
            };
            self.offset += 1;
            value = value * 16 + digit as u32;
        }
        Ok(value)
    }

    fn string(&mut self) -> Result<String, Error> {
        if !self.take(b'"') {
            return Err(self.error("Expected quoted string"));
        }
        let mut result = String::new();
        loop {
            match self.peek() {
                None => return Err(self.error("Unterminated JSON string")),
                Some(b'"') => {
                    self.offset += 1;
                    return Ok(result);
                }
                Some(b'\\') => {
                    self.offset += 1;
                    let escaped = self.peek().ok_or_else(|| self.error("Unfinished escape"))?;
                    self.offset += 1;
                    result.push(match escaped {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let mut scalar = self.hex4()?;
                            if (0xd800..=0xdbff).contains(&scalar) {
                                if !self.take(b'\\') || !self.take(b'u') {
                                    return Err(self.error("Expected low surrogate escape"));
                                }
                                let low = self.hex4()?;
                                if !(0xdc00..=0xdfff).contains(&low) {
                                    return Err(self.error("Invalid low surrogate"));
                                }
                                scalar = 0x10000 + (scalar - 0xd800) * 0x400 + low - 0xdc00;
                            }
                            char::from_u32(scalar)
                                .ok_or_else(|| self.error("Invalid Unicode scalar"))?
                        }
                        _ => return Err(self.error("Invalid JSON escape")),
                    });
                }
                Some(0..=31) => return Err(self.error("Unescaped control character")),
                _ => {
                    let character = self.source[self.offset..].chars().next().unwrap();
                    self.offset += character.len_utf8();
                    result.push(character);
                }
            }
        }
    }

    fn digits(&mut self) -> Result<(), Error> {
        let start = self.offset;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.offset += 1;
        }
        if self.offset == start {
            Err(self.error("Expected digit"))
        } else {
            Ok(())
        }
    }

    fn number(&mut self) -> Result<Value, Error> {
        let start = self.offset;
        self.take(b'-');
        if !self.take(b'0') {
            self.digits()?;
        }
        let mut decimal_point = false;
        if self.take(b'.') {
            decimal_point = true;
            self.digits()?;
        }
        let exponent = self.take(b'e') || self.take(b'E');
        if exponent {
            if !self.take(b'+') {
                self.take(b'-');
            }
            self.digits()?;
        }
        let text = &self.source[start..self.offset];
        if !decimal_point && !(exponent && self.float_exponents) {
            if let Some((mantissa, exponent)) = text.split_once(['e', 'E']) {
                let digits = mantissa.trim_start_matches('-');
                if digits.bytes().all(|c| c == b'0') {
                    return Ok(Value::Integer(0));
                }
                if let Ok(exponent) = exponent.parse::<i64>() {
                    if exponent >= 0 {
                        if exponent as u64 > 19 || digits.len() + exponent as usize > 19 {
                            return Err(self.error("Integer outside signed 64-bit range"));
                        }
                        let scaled = mantissa.to_owned() + &"0".repeat(exponent as usize);
                        return Ok(Value::Integer(
                            scaled
                                .parse()
                                .map_err(|_| self.error("Integer outside signed 64-bit range"))?,
                        ));
                    }
                    let places = exponent.unsigned_abs();
                    if places <= digits.len() as u64 {
                        let split = digits.len() - places as usize;
                        if digits[split..].bytes().all(|c| c == b'0') {
                            let scaled = format!(
                                "{}{}",
                                if mantissa.starts_with('-') { "-" } else { "" },
                                &digits[..split]
                            );
                            return Ok(Value::Integer(scaled.parse().map_err(|_| {
                                self.error("Integer outside signed 64-bit range")
                            })?));
                        }
                    }
                } else if !exponent.starts_with('-') {
                    return Err(self.error("Integer outside signed 64-bit range"));
                }
                // A nonintegral decimal exponent is represented as binary64.
                // Exact Fraction semantics remain a documented runtime gap.
            } else {
                return Ok(Value::Integer(
                    text.parse()
                        .map_err(|_| self.error("Integer outside signed 64-bit range"))?,
                ));
            }
        }
        {
            let value: f64 = text
                .parse()
                .map_err(|_| self.error("Invalid floating-point number"))?;
            if !value.is_finite() {
                return Err(self.error("Nonfinite JSON number"));
            }
            Ok(Value::Float(value))
        }
    }
}

pub fn parse(source: &str) -> Result<Value, Error> {
    parse_numbers(source, false)
}

/// Preserve the JSON integer/float token distinction used by configuration
/// readers: exponent notation is floating-point even when mathematically integral.
/// The default parser retains the existing STONJSON-compatible number behavior.
pub fn parse_with_float_exponents(source: &str) -> Result<Value, Error> {
    parse_numbers(source, true)
}

fn parse_numbers(source: &str, float_exponents: bool) -> Result<Value, Error> {
    if source.len() > MAX_BYTES {
        return Err(Error {
            offset: 0,
            message: "JSON byte limit exceeded",
        });
    }
    let mut reader = Reader {
        source,
        offset: 0,
        nodes: 0,
        float_exponents,
    };
    let value = reader.value(0)?;
    reader.whitespace();
    if reader.offset != source.len() {
        return Err(reader.error("Trailing JSON data"));
    }
    Ok(value)
}

pub(crate) fn float_text(value: f64) -> String {
    let mut text = value.to_string();
    if value.is_finite() && !text.contains(['.', 'e', 'E']) {
        text.push_str(".0");
    }
    text
}

struct Writer {
    output: String,
    nodes: usize,
}

impl Writer {
    fn check(&self) -> Result<(), Error> {
        if self.output.len() > MAX_BYTES {
            Err(Error {
                offset: self.output.len(),
                message: "JSON byte limit exceeded",
            })
        } else {
            Ok(())
        }
    }

    fn string(&mut self, text: &str) -> Result<(), Error> {
        self.output.push('"');
        for character in text.chars() {
            match character {
                '"' => self.output.push_str("\\\""),
                '\\' => self.output.push_str("\\\\"),
                '\n' => self.output.push_str("\\n"),
                '\r' => self.output.push_str("\\r"),
                '\t' => self.output.push_str("\\t"),
                c if c < ' ' => self.output.push_str(&format!("\\u{:04x}", c as u32)),
                c => self.output.push(c),
            }
            self.check()?;
        }
        self.output.push('"');
        self.check()
    }

    fn value(&mut self, value: &Value, depth: usize) -> Result<(), Error> {
        self.nodes += 1;
        if depth > MAX_DEPTH || self.nodes > MAX_NODES {
            return Err(Error {
                offset: self.output.len(),
                message: "JSON nesting or node limit exceeded",
            });
        }
        match value {
            Value::Null => self.output.push_str("null"),
            Value::Boolean(b) => self.output.push_str(if *b { "true" } else { "false" }),
            Value::Integer(n) => self.output.push_str(&n.to_string()),
            Value::Float(n) => {
                if !n.is_finite() {
                    return Err(Error {
                        offset: self.output.len(),
                        message: "Nonfinite JSON number",
                    });
                }
                self.output.push_str(&float_text(*n));
            }
            Value::String(text) => self.string(text)?,
            Value::Array(values) => {
                self.output.push('[');
                for (index, value) in values.iter().enumerate() {
                    if index != 0 {
                        self.output.push(',');
                    }
                    self.value(value, depth + 1)?;
                }
                self.output.push(']');
            }
            Value::Object(values) => {
                self.output.push('{');
                for (index, (key, value)) in values.iter().enumerate() {
                    if index != 0 {
                        self.output.push(',');
                    }
                    self.string(key)?;
                    self.output.push(':');
                    self.value(value, depth + 1)?;
                }
                self.output.push('}');
            }
        }
        self.check()
    }
}

pub fn stringify(value: &Value) -> Result<String, Error> {
    let mut writer = Writer {
        output: String::new(),
        nodes: 0,
    };
    writer.value(value, 0)?;
    Ok(writer.output)
}
