//! Stable syntax-tree JSON for CLI inspection and independent comparison tests.
//! Separate from the service JSON protocol parser/encoder in `json`.

use crate::parser::{Declaration, Expr, Literal, Message, Method, Sequence};

fn text(value: &str) -> String {
    let mut result = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            c if c < ' ' => result.push_str(&format!("\\u{:04x}", c as u32)),
            c => result.push(c),
        }
    }
    result.push('"');
    result
}

fn list(values: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", values.into_iter().collect::<Vec<_>>().join(","))
}

fn strings(values: &[String]) -> String {
    list(values.iter().map(|s| text(s)))
}

impl Literal {
    pub fn to_json(&self) -> String {
        match self {
            Self::FloatBits(bits) => list([text("float-bits"), text(&bits.to_string())]),
            Self::Integer(s) => list([text("integer"), text(s)]),
            Self::String(s) => list([text("string"), text(s)]),
            Self::Symbol(s) => list([text("symbol"), text(s)]),
            Self::Character(c) => list([text("character"), text(&c.to_string())]),
            Self::Boolean(b) => list([text("boolean"), text(if *b { "true" } else { "false" })]),
            Self::Nil => list([text("nil")]),
            Self::Array(values) => list([
                text("literal-array"),
                list(values.iter().map(Self::to_json)),
            ]),
            Self::Bytes(values) => list([
                text("bytes"),
                list(values.iter().map(|b| text(&b.to_string()))),
            ]),
        }
    }
}

impl Message {
    fn to_json(&self) -> String {
        list([
            text(&self.selector),
            list(self.arguments.iter().map(Expr::to_json)),
        ])
    }
}

impl Expr {
    pub fn to_json(&self) -> String {
        match self {
            Self::Variable(name) => list([text("variable"), text(name)]),
            Self::Literal(value) => value.to_json(),
            Self::Assign(name, value) => list([text("assign"), text(name), value.to_json()]),
            Self::Return(value) => list([text("return"), value.to_json()]),
            Self::Send(receiver, message) => list([
                text("send"),
                receiver.to_json(),
                text(&message.selector),
                list(message.arguments.iter().map(Self::to_json)),
            ]),
            Self::Cascade(receiver, messages) => list([
                text("cascade"),
                receiver.to_json(),
                list(messages.iter().map(Message::to_json)),
            ]),
            Self::Block(arguments, body) => {
                list([text("block"), strings(arguments), body.to_json()])
            }
            Self::Array(values) => list([text("array"), list(values.iter().map(Self::to_json))]),
        }
    }
}

impl Sequence {
    pub fn to_json(&self) -> String {
        list([
            text("sequence"),
            strings(&self.temporaries),
            list(self.statements.iter().map(Expr::to_json)),
        ])
    }
}

impl Method {
    pub fn to_json(&self) -> String {
        list([
            text("method"),
            text(&self.selector),
            strings(&self.arguments),
            self.body.to_json(),
        ])
    }
}

/// Flatten method sections to declarations, matching what a file-in installs.
pub fn file_json(declarations: &[Declaration]) -> String {
    let mut items = Vec::new();
    for declaration in declarations {
        match declaration {
            Declaration::DoIt(body) => items.push(list([text("doit"), body.to_json()])),
            Declaration::Methods {
                class_name,
                class_side,
                category,
                methods,
            } => {
                for method in methods {
                    items.push(list([
                        text("method-declaration"),
                        text(class_name),
                        text(if *class_side { "true" } else { "false" }),
                        text(category),
                        method.to_json(),
                    ]));
                }
            }
        }
    }
    list(items)
}
