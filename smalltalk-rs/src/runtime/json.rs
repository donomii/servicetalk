//! Map wire JSON to real Smalltalk arrays/dictionaries via the core protocol.

use super::*;
use crate::json::{self, Value as Json};

fn account_string(bytes: &mut usize, length: usize) -> Result<(), Signal> {
    if length > json::MAX_BYTES - *bytes {
        return Err(failure("JSON byte limit exceeded"));
    }
    *bytes += length;
    Ok(())
}

impl Runtime {
    /// Parse service JSON into this runtime. Integers are checked i64, decimal
    /// fractions/nonintegral exponents are finite binary64; no external parser.
    pub fn json_parse(&mut self, source: &str) -> Result<Value, RuntimeError> {
        self.steps = 0;
        let answer = self.decode_json(source);
        Self::result(answer)
    }

    /// Parse a document while preserving floating-point exponent tokens.
    /// This is separate from STONJSON's service-data number conventions.
    pub fn json_parse_with_float_exponents(&mut self, source: &str) -> Result<Value, RuntimeError> {
        self.steps = 0;
        let value =
            json::parse_with_float_exponents(source).map_err(|e| RuntimeError(e.to_string()))?;
        let answer = self.import_json(value);
        Self::result(answer)
    }

    /// Encode ordinary service values as wire JSON, distinct from tagged CLI
    /// inspection. Match STONJSON's rejection of shared container references,
    /// including cycles; unsupported types also fail.
    pub fn json_stringify(&mut self, value: &Value) -> Result<String, RuntimeError> {
        self.steps = 0;
        Self::result(self.encode_json(value))
    }

    pub(super) fn decode_json(&mut self, source: &str) -> Answer {
        let value = json::parse(source).map_err(|e| failure(e.to_string()))?;
        self.import_json(value)
    }

    fn import_json(&mut self, value: Json) -> Answer {
        self.tick()?;
        Ok(match value {
            Json::Null => Value::Nil,
            Json::Boolean(b) => Value::Boolean(b),
            Json::Integer(n) => Value::Integer(n),
            Json::Float(n) => Value::Float(n.to_bits()),
            Json::String(s) => self.allocate(Object::String(s)),
            Json::Array(values) => {
                let values = values
                    .into_iter()
                    .map(|v| self.import_json(v))
                    .collect::<Result<_, _>>()?;
                self.allocate(Object::Array(values, false))
            }
            Json::Object(values) => {
                let dictionary = self.send(
                    Value::Class(self.heap.globals["Dictionary"]),
                    "new",
                    vec![],
                    None,
                )?;
                for (key, value) in values {
                    let key = self.allocate(Object::String(key));
                    let value = self.import_json(value)?;
                    self.send(dictionary.clone(), "at:put:", vec![key, value], None)?;
                }
                dictionary
            }
        })
    }

    pub(super) fn encode_json(&mut self, value: &Value) -> Result<String, Signal> {
        let value = self.export_json(value, 0, &mut HashSet::new(), &mut 0)?;
        json::stringify(&value).map_err(|e| failure(e.to_string()))
    }

    fn export_json(
        &mut self,
        value: &Value,
        depth: usize,
        seen: &mut HashSet<usize>,
        string_bytes: &mut usize,
    ) -> Result<Json, Signal> {
        self.tick()?;
        if depth > json::MAX_DEPTH {
            return Err(failure("JSON nesting limit exceeded"));
        }
        // Bound intermediate string copies before building the wire tree. The
        // writer separately bounds the final escaped document, including keys,
        // punctuation and numeric text.
        match value {
            Value::Symbol(s) => account_string(string_bytes, s.len())?,
            Value::Reference(id) => {
                if let Object::String(s) = &self.heap.objects[*id] {
                    account_string(string_bytes, s.len())?;
                }
            }
            _ => {}
        }
        Ok(match value {
            Value::Nil => Json::Null,
            Value::Boolean(b) => Json::Boolean(*b),
            Value::Integer(n) => Json::Integer(*n),
            Value::Float(bits) => Json::Float(f64::from_bits(*bits)),
            Value::Symbol(s) => Json::String(s.clone()),
            Value::Reference(id) => {
                if !matches!(self.heap.objects[*id], Object::String(_)) && !seen.insert(*id) {
                    return Err(failure("Cannot encode shared or cyclic JSON container"));
                }
                let result = match self.heap.objects[*id].clone() {
                    Object::String(s) => Json::String(s),
                    Object::Array(values, _) => Json::Array(
                        values
                            .iter()
                            .map(|v| self.export_json(v, depth + 1, seen, string_bytes))
                            .collect::<Result<_, _>>()?,
                    ),
                    Object::Instance { class, .. }
                        if self.inherits(class, self.heap.globals["Dictionary"]) =>
                    {
                        let keys = self.send(value.clone(), "keys", vec![], None)?;
                        let mut members = Vec::new();
                        for key in self.array(&keys)? {
                            let length = match &key {
                                Value::Symbol(s) => s.len(),
                                Value::Reference(id) => match &self.heap.objects[*id] {
                                    Object::String(s) => s.len(),
                                    _ => return Err(failure("Expected string JSON key")),
                                },
                                _ => return Err(failure("Expected string JSON key")),
                            };
                            account_string(string_bytes, length)?;
                            let text = self.string(&key)?;
                            let item = self.send(value.clone(), "at:", vec![key], None)?;
                            members.push((
                                text,
                                self.export_json(&item, depth + 1, seen, string_bytes)?,
                            ));
                        }
                        Json::Object(members)
                    }
                    _ => return Err(failure("Unsupported JSON object type")),
                };
                result
            }
            _ => return Err(failure("Unsupported JSON value type")),
        })
    }
}
