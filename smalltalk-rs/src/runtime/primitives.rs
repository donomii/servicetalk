//! Initial native core operations. Application/service methods remain Smalltalk.

use super::*;

fn arity(arguments: &[Value], count: usize) -> Result<(), Signal> {
    if arguments.len() == count {
        Ok(())
    } else {
        Err(failure("Wrong argument count"))
    }
}

fn checked(value: Option<i64>) -> Answer {
    value
        .map(Value::Integer)
        .ok_or_else(|| failure("Integer overflow outside supported signed 64-bit range"))
}

impl Runtime {
    pub(super) fn inherits(&self, class: usize, expected: usize) -> bool {
        let mut next = Some(class);
        while let Some(id) = next {
            if id == expected {
                return true;
            }
            next = self.heap.classes[id].parent;
        }
        false
    }

    fn equal(
        &mut self,
        left: &Value,
        right: &Value,
        seen: &mut HashSet<(usize, usize)>,
    ) -> Result<bool, Signal> {
        self.tick()?;
        match (left, right) {
            (Value::Float(a), Value::Float(b)) => {
                return Ok(f64::from_bits(*a) == f64::from_bits(*b))
            }
            (Value::Integer(n), Value::Float(bits)) | (Value::Float(bits), Value::Integer(n)) => {
                let float = f64::from_bits(*bits);
                return Ok(float >= i64::MIN as f64
                    && float < 9223372036854775808.0
                    && float.fract() == 0.0
                    && float as i64 == *n);
            }
            _ => {}
        }
        if left == right {
            return Ok(true);
        }
        if let (Ok(a), Ok(b)) = (self.string(left), self.string(right)) {
            return Ok(a == b);
        }
        if let (Value::Reference(a), Value::Reference(b)) = (left, right) {
            if !seen.insert((*a, *b)) {
                return Err(failure("Cyclic array equality is not supported"));
            }
            let result = match (self.heap.objects[*a].clone(), self.heap.objects[*b].clone()) {
                (Object::Array(a, _), Object::Array(b, _)) => {
                    if a.len() != b.len() {
                        false
                    } else {
                        let mut equal = true;
                        for (a, b) in a.iter().zip(&b) {
                            let same = if self
                                .lookup(self.class_of(a), matches!(a, Value::Class(_)), "=")
                                .is_some()
                            {
                                let Value::Boolean(same) =
                                    self.send(a.clone(), "=", vec![b.clone()], None)?
                                else {
                                    return Err(failure("Expected boolean equality result"));
                                };
                                same
                            } else {
                                self.equal(a, b, seen)?
                            };
                            if !same {
                                equal = false;
                                break;
                            }
                        }
                        equal
                    }
                }
                (Object::Bytes(a, _), Object::Bytes(b, _)) => a == b,
                _ => false,
            };
            seen.remove(&(*a, *b));
            return Ok(result);
        }
        Ok(false)
    }

    pub(super) fn block_arity(&self, block: &Value) -> Result<usize, Signal> {
        if let Value::Reference(id) = block {
            if let Object::Closure { code, .. } = self.heap.objects[*id] {
                return Ok(self.heap.codes[code].arguments.len());
            }
        }
        Err(failure("Expected block"))
    }

    pub(super) fn cull(&mut self, block: Value, argument: Value) -> Answer {
        let arguments = if self.block_arity(&block)? == 0 {
            vec![]
        } else {
            vec![argument]
        };
        self.block(block, arguments)
    }

    fn size(&self, value: &Value) -> Option<usize> {
        match value {
            Value::Symbol(s) => Some(s.chars().count()),
            Value::Reference(id) => match &self.heap.objects[*id] {
                Object::String(s) => Some(s.chars().count()),
                Object::Array(v, _) => Some(v.len()),
                Object::Bytes(v, _) => Some(v.len()),
                _ => None,
            },
            _ => None,
        }
    }

    fn index(&self, value: &Value, length: usize) -> Result<usize, Signal> {
        let n = Self::integer(value)?;
        if n < 1 || n as u64 > length as u64 {
            Err(failure("Index out of bounds"))
        } else {
            Ok(n as usize - 1)
        }
    }

    pub(super) fn primitive(
        &mut self,
        receiver: Value,
        selector: &str,
        arguments: &[Value],
    ) -> Option<Answer> {
        if let Some(answer) = self.process_primitive(&receiver, selector, arguments) {
            return Some(answer);
        }
        if let Some(answer) = self.server_primitive(&receiver, selector, arguments) {
            return Some(answer);
        }
        if let Some(answer) = self.host_primitive(&receiver, selector, arguments) {
            return Some(answer);
        }
        if let Some(answer) = self.file_primitive(&receiver, selector, arguments) {
            return Some(answer);
        }
        // Returning None lets normal doesNotUnderstand: dispatch handle the send.
        macro_rules! answer {
            ($body:block) => {
                return Some((|| -> Answer { $body })())
            };
        }
        let object_protocol = self.inherits(self.class_of(&receiver), self.heap.globals["Object"]);
        match selector {
            "==" | "~~" => answer!({
                arity(arguments, 1)?;
                Ok(Value::Boolean(
                    (receiver == arguments[0]) == (selector == "=="),
                ))
            }),
            "=" | "~=" if object_protocol => answer!({
                arity(arguments, 1)?;
                let result = self.equal(&receiver, &arguments[0], &mut HashSet::new())?;
                Ok(Value::Boolean(result == (selector == "=")))
            }),
            "initialize" => answer!({
                arity(arguments, 0)?;
                Ok(receiver)
            }),
            "yourself" if object_protocol => answer!({
                arity(arguments, 0)?;
                Ok(receiver)
            }),
            "class" if !matches!(receiver, Value::Class(_)) => answer!({
                arity(arguments, 0)?;
                Ok(Value::Class(self.class_of(&receiver)))
            }),
            "isKindOf:" if object_protocol => answer!({
                arity(arguments, 1)?;
                let Value::Class(class) = arguments[0] else {
                    return Err(failure("Expected class"));
                };
                Ok(Value::Boolean(
                    self.inherits(self.class_of(&receiver), class),
                ))
            }),
            "isNil" => answer!({
                arity(arguments, 0)?;
                Ok(Value::Boolean(receiver == Value::Nil))
            }),
            "notNil" if object_protocol => answer!({
                arity(arguments, 0)?;
                Ok(Value::Boolean(receiver != Value::Nil))
            }),
            "isInteger" | "isFloat" | "isString" | "isSymbol" | "isArray" if object_protocol => {
                answer!({
                    arity(arguments, 0)?;
                    let yes = match selector {
                        "isInteger" => matches!(receiver, Value::Integer(_)),
                        "isFloat" => matches!(receiver, Value::Float(_)),
                        "isSymbol" => matches!(receiver, Value::Symbol(_)),
                        "isString" => self.string(&receiver).is_ok(),
                        _ => self.array(&receiver).is_ok(),
                    };
                    Ok(Value::Boolean(yes))
                })
            }
            "ifNil:" | "ifNotNil:" | "ifNil:ifNotNil:" | "ifNotNil:ifNil:" => answer!({
                let both = selector.matches(':').count() == 2;
                arity(arguments, if both { 2 } else { 1 })?;
                let nil = receiver == Value::Nil;
                if !both {
                    if nil == (selector == "ifNil:") {
                        return if nil {
                            self.block(arguments[0].clone(), vec![])
                        } else {
                            self.cull(arguments[0].clone(), receiver)
                        };
                    }
                    return Ok(if nil { Value::Nil } else { receiver });
                }
                let index = if nil == selector.starts_with("ifNil:") {
                    0
                } else {
                    1
                };
                if nil {
                    self.block(arguments[index].clone(), vec![])
                } else {
                    self.cull(arguments[index].clone(), receiver)
                }
            }),
            "error:" if object_protocol => answer!({
                arity(arguments, 1)?;
                Err(failure(self.string(&arguments[0])?))
            }),
            "perform:" | "perform:withArguments:" if object_protocol => answer!({
                arity(arguments, if selector == "perform:" { 1 } else { 2 })?;
                let Value::Symbol(name) = &arguments[0] else {
                    return Err(failure("Expected selector symbol"));
                };
                let values = if arguments.len() == 2 {
                    self.array(&arguments[1])?
                } else {
                    vec![]
                };
                self.send(receiver, name, values, None)
            }),
            "copy" if object_protocol => answer!({
                arity(arguments, 0)?;
                if let Value::Reference(id) = receiver {
                    let object = match self.heap.objects[id].clone() {
                        Object::Process(_)
                        | Object::Semaphore { .. }
                        | Object::Queue { .. }
                        | Object::HttpListener(_)
                        | Object::HttpConnection(_)
                        | Object::Stdout
                        | Object::Stderr
                        | Object::FileStream(_) => {
                            return Err(failure("Copying scheduler resources is unsupported"));
                        }
                        Object::Array(values, _) => Object::Array(values, false),
                        Object::Bytes(values, _) => Object::Bytes(values, false),
                        other => other,
                    };
                    return Ok(self.allocate(object));
                }
                Ok(receiver)
            }),
            "asString" => {
                let text = match &receiver {
                    Value::Integer(n) => Some(n.to_string()),
                    Value::Float(bits) => Some(crate::json::float_text(f64::from_bits(*bits))),
                    Value::Boolean(b) => Some(b.to_string()),
                    Value::Nil => Some("nil".into()),
                    Value::Character(c) => Some(c.to_string()),
                    Value::Symbol(s) => Some(s.clone()),
                    _ => None,
                };
                if let Some(text) = text {
                    answer!({
                        arity(arguments, 0)?;
                        Ok(self.allocate(Object::String(text)))
                    });
                }
                if self.string(&receiver).is_ok() {
                    answer!({
                        arity(arguments, 0)?;
                        Ok(receiver)
                    });
                }
            }
            "asSymbol" if self.string(&receiver).is_ok() => answer!({
                arity(arguments, 0)?;
                Ok(Value::Symbol(self.string(&receiver)?))
            }),
            "size" | "isEmpty" | "isNotEmpty" if self.size(&receiver).is_some() => answer!({
                arity(arguments, 0)?;
                let size = self.size(&receiver).unwrap();
                Ok(if selector == "size" {
                    Value::Integer(size as i64)
                } else {
                    Value::Boolean((size == 0) == (selector == "isEmpty"))
                })
            }),
            "," if self.string(&receiver).is_ok() => answer!({
                arity(arguments, 1)?;
                let text = self.string(&receiver)? + &self.string(&arguments[0])?;
                Ok(self.allocate(Object::String(text)))
            }),
            "<" | ">" | "<=" | ">=" if self.string(&receiver).is_ok() => answer!({
                arity(arguments, 1)?;
                let left = self.string(&receiver)?;
                let right = self.string(&arguments[0])?;
                Ok(Value::Boolean(match selector {
                    "<" => left < right,
                    ">" => left > right,
                    "<=" => left <= right,
                    _ => left >= right,
                }))
            }),
            "at:" if self.size(&receiver).is_some() => answer!({
                arity(arguments, 1)?;
                let index = self.index(&arguments[0], self.size(&receiver).unwrap())?;
                if let Ok(text) = self.string(&receiver) {
                    return Ok(Value::Character(text.chars().nth(index).unwrap()));
                }
                if let Value::Reference(id) = receiver {
                    return Ok(match &self.heap.objects[id] {
                        Object::Array(values, _) => values[index].clone(),
                        Object::Bytes(values, _) => Value::Integer(values[index] as i64),
                        _ => unreachable!(),
                    });
                }
                unreachable!()
            }),
            "at:put:"
                if self.array(&receiver).is_ok()
                    || matches!(&receiver, Value::Reference(id) if matches!(self.heap.objects[*id], Object::Bytes(_, _))) =>
            {
                answer!({
                    arity(arguments, 2)?;
                    let index = self.index(&arguments[0], self.size(&receiver).unwrap())?;
                    let Value::Reference(id) = receiver else {
                        unreachable!()
                    };
                    match &mut self.heap.objects[id] {
                        Object::Array(values, false) => values[index] = arguments[1].clone(),
                        Object::Bytes(values, false) => {
                            values[index] = u8::try_from(Self::integer(&arguments[1])?)
                                .map_err(|_| failure("Byte must be 0..255"))?
                        }
                        _ => return Err(failure("ModificationForbidden: read-only literal")),
                    }
                    Ok(arguments[1].clone())
                })
            }
            "do:" | "collect:" | "withIndexDo:" if self.array(&receiver).is_ok() => answer!({
                arity(arguments, 1)?;
                let mut results = Vec::new();
                let Value::Reference(id) = receiver else {
                    unreachable!()
                };
                let size = self.size(&receiver).unwrap();
                for index in 0..size {
                    let Object::Array(values, _) = &self.heap.objects[id] else {
                        unreachable!()
                    };
                    let item = values[index].clone();
                    let args = if selector == "withIndexDo:" {
                        vec![item, Value::Integer(index as i64 + 1)]
                    } else {
                        vec![item]
                    };
                    results.push(self.block(arguments[0].clone(), args)?);
                }
                Ok(if selector == "collect:" {
                    self.allocate(Object::Array(results, false))
                } else {
                    receiver
                })
            }),
            _ => {}
        }

        if let Value::Class(class) = receiver {
            if self.heap.globals.get("STHttpTransport") == Some(&class)
                && selector == "requestPath:"
            {
                answer!({
                    arity(arguments, 1)?;
                    let path = crate::http::request_path(&self.string(&arguments[0])?)
                        .map_err(|e| failure(e.to_string()))?;
                    Ok(self.allocate(Object::String(path)))
                });
            }
            if self.heap.globals.get("STHttpTransport") == Some(&class)
                && matches!(selector, "post:body:timeout:" | "get:timeout:")
            {
                answer!({
                    let get = selector == "get:timeout:";
                    arity(arguments, if get { 2 } else { 3 })?;
                    let url = self.string(&arguments[0])?;
                    let body = if get {
                        String::new()
                    } else {
                        self.string(&arguments[1])?
                    };
                    let seconds = Self::integer(&arguments[if get { 1 } else { 2 }])?;
                    if !(1..=300).contains(&seconds) {
                        return Err(failure("HTTP timeout must be 1..300 seconds"));
                    }
                    let response = self
                        .without_heap(|| {
                            let timeout = std::time::Duration::from_secs(seconds as u64);
                            if get {
                                crate::http::get(&url, timeout)
                            } else {
                                crate::http::post(&url, body.as_bytes(), timeout)
                            }
                        })?
                        .map_err(|e| failure(e.to_string()))?;
                    let text = String::from_utf8(response.body)
                        .map_err(|_| failure("HTTP JSON response is not UTF-8"))?;
                    let contents = self.allocate(Object::String(text));
                    self.send(
                        Value::Class(self.heap.globals["ZnResponse"]),
                        "code:contents:",
                        vec![Value::Integer(response.status as i64), contents],
                        None,
                    )
                });
            }
            if self.heap.globals.get("STONJSON") == Some(&class) {
                match selector {
                    "fromString:" => answer!({
                        arity(arguments, 1)?;
                        self.decode_json(&self.string(&arguments[0])?)
                    }),
                    "toString:" => answer!({
                        arity(arguments, 1)?;
                        let text = self.encode_json(&arguments[0])?;
                        Ok(self.allocate(Object::String(text)))
                    }),
                    _ => {}
                }
            }
            if selector == "name" {
                answer!({
                    arity(arguments, 0)?;
                    Ok(Value::Symbol(self.heap.classes[class].name.clone()))
                });
            }
            if selector == "subclass:instanceVariableNames:classVariableNames:package:" {
                answer!({
                    arity(arguments, 4)?;
                    let Value::Symbol(name) = &arguments[0] else {
                        return Err(failure("Expected class name symbol"));
                    };
                    if self.heap.globals.contains_key(name) {
                        return Err(failure("Class already exists"));
                    }
                    if !self.string(&arguments[2])?.trim().is_empty() {
                        return Err(failure("Class variables are not implemented"));
                    }
                    self.string(&arguments[3])?;
                    let mut slots = self.heap.classes[class].slots.clone();
                    for slot in self.string(&arguments[1])?.split_whitespace() {
                        if slots.iter().any(|name| name == slot)
                            || matches!(
                                slot,
                                "self" | "super" | "nil" | "true" | "false" | "thisContext"
                            )
                        {
                            return Err(failure("Invalid or duplicate instance variable"));
                        }
                        slots.push(slot.into());
                    }
                    Ok(Value::Class(self.add_class(
                        name.clone(),
                        Some(class),
                        slots,
                    )))
                });
            }
            if selector == "new" || selector == "basicNew" || selector == "new:" {
                answer!({
                    arity(arguments, if selector == "new:" { 1 } else { 0 })?;
                    let size = if selector == "new:" {
                        Self::integer(&arguments[0])?
                    } else {
                        0
                    };
                    if !(0..=1_000_000).contains(&size) {
                        return Err(failure("Indexed allocation size must be 0..1000000"));
                    }
                    let value = match self.heap.classes[class].name.as_str() {
                        "Semaphore" if selector != "new:" => self.allocate(Object::Semaphore {
                            excess: 0,
                            waiters: VecDeque::new(),
                        }),
                        "SharedQueue" if selector != "new:" => self.allocate(Object::Queue {
                            items: VecDeque::new(),
                            waiters: VecDeque::new(),
                        }),
                        "Array" => {
                            self.allocate(Object::Array(vec![Value::Nil; size as usize], false))
                        }
                        "ByteArray" => self.allocate(Object::Bytes(vec![0; size as usize], false)),
                        "String" if size == 0 => self.allocate(Object::String(String::new())),
                        _ if selector == "new:" => {
                            return Err(failure(
                                "Indexed allocation is not supported for this class",
                            ))
                        }
                        _ => self.allocate(Object::Instance {
                            class,
                            slots: vec![Value::Nil; self.heap.classes[class].slots.len()],
                        }),
                    };
                    if selector == "new" {
                        self.send(value, "initialize", vec![], None)
                    } else {
                        Ok(value)
                    }
                });
            }
            if class == self.heap.globals["Array"]
                && !arguments.is_empty()
                && selector == "with:".repeat(arguments.len())
            {
                return Some(Ok(self.allocate(Object::Array(arguments.to_vec(), false))));
            }
        }

        if let Value::Integer(n) = receiver {
            match selector {
                "+" | "-" | "*" | "//" | "\\\\" | "<" | ">" | "<=" | ">=" => answer!({
                    arity(arguments, 1)?;
                    let rhs = Self::integer(&arguments[0])?;
                    match selector {
                        "+" => checked(n.checked_add(rhs)),
                        "-" => checked(n.checked_sub(rhs)),
                        "*" => checked(n.checked_mul(rhs)),
                        "<" => Ok(Value::Boolean(n < rhs)),
                        ">" => Ok(Value::Boolean(n > rhs)),
                        "<=" => Ok(Value::Boolean(n <= rhs)),
                        ">=" => Ok(Value::Boolean(n >= rhs)),
                        _ => {
                            // The quotient overflows here, but the remainder is
                            // still representable. Do not evaluate MIN % -1.
                            if selector == "\\\\" && n == i64::MIN && rhs == -1 {
                                return Ok(Value::Integer(0));
                            }
                            let mut quotient = n
                                .checked_div(rhs)
                                .ok_or_else(|| failure("Division by zero or integer overflow"))?;
                            let mut remainder = n % rhs;
                            if remainder != 0 && (n < 0) != (rhs < 0) {
                                quotient -= 1;
                                remainder += rhs;
                            }
                            Ok(Value::Integer(if selector == "//" {
                                quotient
                            } else {
                                remainder
                            }))
                        }
                    }
                }),
                "negated" | "abs" => answer!({
                    arity(arguments, 0)?;
                    checked(if selector == "abs" {
                        n.checked_abs()
                    } else {
                        n.checked_neg()
                    })
                }),
                "between:and:" => answer!({
                    arity(arguments, 2)?;
                    Ok(Value::Boolean(
                        n >= Self::integer(&arguments[0])? && n <= Self::integer(&arguments[1])?,
                    ))
                }),
                "timesRepeat:" => answer!({
                    arity(arguments, 1)?;
                    for _ in 0..n {
                        self.block(arguments[0].clone(), vec![])?;
                    }
                    Ok(receiver)
                }),
                "to:do:" => answer!({
                    arity(arguments, 2)?;
                    let end = Self::integer(&arguments[0])?;
                    for index in n..=end {
                        self.block(arguments[1].clone(), vec![Value::Integer(index)])?;
                    }
                    Ok(receiver)
                }),
                _ => {}
            }
        }

        if let Value::Boolean(b) = receiver {
            match selector {
                "not" => answer!({
                    arity(arguments, 0)?;
                    Ok(Value::Boolean(!b))
                }),
                "ifTrue:" | "ifFalse:" | "ifTrue:ifFalse:" | "ifFalse:ifTrue:" | "and:" | "or:" => {
                    answer!({
                        let both = selector.matches(':').count() == 2;
                        arity(arguments, if both { 2 } else { 1 })?;
                        if both {
                            let index = if b == selector.starts_with("ifTrue:") {
                                0
                            } else {
                                1
                            };
                            return self.block(arguments[index].clone(), vec![]);
                        }
                        let selected = match selector {
                            "ifTrue:" | "and:" => b,
                            _ => !b,
                        };
                        if selected {
                            self.block(arguments[0].clone(), vec![])
                        } else if selector == "and:" || selector == "or:" {
                            Ok(Value::Boolean(b))
                        } else {
                            Ok(Value::Nil)
                        }
                    })
                }
                "&" | "|" => answer!({
                    arity(arguments, 1)?;
                    let Value::Boolean(other) = arguments[0] else {
                        return Err(failure("Expected boolean"));
                    };
                    Ok(Value::Boolean(if selector == "&" {
                        b && other
                    } else {
                        b || other
                    }))
                }),
                _ => {}
            }
        }

        if let Value::Symbol(symbol) = &receiver {
            if selector == "numArgs" {
                answer!({
                    arity(arguments, 0)?;
                    let keywords = symbol.matches(':').count();
                    let count = if keywords != 0 {
                        keywords
                    } else if symbol.chars().all(crate::binary) {
                        1
                    } else {
                        0
                    };
                    Ok(Value::Integer(count as i64))
                });
            }
        }

        if let Value::Reference(id) = receiver {
            if matches!(selector, "signal" | "pass")
                && self.inherits(self.class_of(&receiver), self.heap.globals["Exception"])
            {
                answer!({
                    arity(arguments, 0)?;
                    self.raise_exception(receiver)
                });
            }
            match self.heap.objects[id].clone() {
                Object::Closure { .. } => match selector {
                    "on:do:" => answer!({
                        arity(arguments, 2)?;
                        self.on_do(receiver, arguments[0].clone(), arguments[1].clone())
                    }),
                    "value" | "value:" | "value:value:" | "value:value:value:" => answer!({
                        arity(arguments, selector.matches(':').count())?;
                        self.block(receiver, arguments.to_vec())
                    }),
                    "valueWithArguments:" => answer!({
                        arity(arguments, 1)?;
                        self.block(receiver, self.array(&arguments[0])?)
                    }),
                    "whileTrue:" | "whileFalse:" => answer!({
                        arity(arguments, 1)?;
                        loop {
                            let Value::Boolean(condition) = self.block(receiver.clone(), vec![])?
                            else {
                                return Err(failure("Expected boolean loop condition"));
                            };
                            if condition != (selector == "whileTrue:") {
                                break;
                            }
                            self.block(arguments[0].clone(), vec![])?;
                        }
                        Ok(Value::Nil)
                    }),
                    "ensure:" => answer!({
                        arity(arguments, 1)?;
                        let result = self.block(receiver, vec![]);
                        self.block(arguments[0].clone(), vec![])?;
                        result
                    }),
                    _ => {}
                },
                Object::Message {
                    selector: name,
                    arguments: values,
                } => match selector {
                    "selector" => answer!({
                        arity(arguments, 0)?;
                        Ok(Value::Symbol(name))
                    }),
                    "arguments" => answer!({
                        arity(arguments, 0)?;
                        Ok(self.allocate(Object::Array(values, false)))
                    }),
                    _ => {}
                },
                _ => {}
            }
        }
        None
    }
}
