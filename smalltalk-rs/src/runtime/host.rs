//! Standard-library host calls required by the existing launch/client scripts.
use super::*;
use std::io::Write;
use std::time::Duration;

impl Runtime {
    pub(super) fn host_primitive(
        &mut self,
        receiver: &Value,
        selector: &str,
        arguments: &[Value],
    ) -> Option<Answer> {
        macro_rules! answer {
            ($count:expr, $body:block) => {
                return Some((|| -> Answer {
                    if arguments.len() != $count {
                        return Err(failure("Wrong argument count"));
                    }
                    $body
                })())
            };
        }
        if let Value::Class(class) = receiver {
            if self.heap.globals.get("STHost") == Some(class) {
                match selector {
                    "environment" => answer!(0, {
                        let dictionary = self.send(
                            Value::Class(self.heap.globals["Dictionary"]),
                            "new",
                            vec![],
                            None,
                        )?;
                        for (key, value) in std::env::vars_os() {
                            if let (Some(key), Some(value)) = (key.to_str(), value.to_str()) {
                                let key = self.allocate(Object::String(key.into()));
                                let value = self.allocate(Object::String(value.into()));
                                self.send(dictionary.clone(), "at:put:", vec![key, value], None)?;
                            }
                        }
                        for (key, value) in self.heap.host_environment.clone() {
                            let key = self.allocate(Object::String(key));
                            let value = self.allocate(Object::String(value));
                            self.send(dictionary.clone(), "at:put:", vec![key, value], None)?;
                        }
                        Ok(dictionary)
                    }),
                    "stdout" => answer!(0, { Ok(self.allocate(Object::Stdout)) }),
                    "stderr" => answer!(0, { Ok(self.allocate(Object::Stderr)) }),
                    "integer:" => answer!(1, {
                        let text = self.string(&arguments[0])?;
                        let integer = text
                            .parse::<i64>()
                            .map_err(|_| failure("Expected decimal integer string"))?;
                        Ok(Value::Integer(integer))
                    }),
                    "fileReference:" => answer!(1, {
                        Ok(self.allocate(Object::FileReference(
                            std::env::current_dir()
                                .map_err(|e| failure(e.to_string()))?
                                .join(self.string(&arguments[0])?),
                        )))
                    }),
                    "isBlank:" => answer!(1, {
                        let text = self.string(&arguments[0])?;
                        Ok(Value::Boolean(text.chars().all(|c| {
                            c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
                        })))
                    }),
                    "resolvePath:relativeTo:" => answer!(2, {
                        let path = std::path::PathBuf::from(self.string(&arguments[0])?);
                        let base = std::path::PathBuf::from(self.string(&arguments[1])?);
                        let resolved = self
                            .without_heap(|| crate::paths::resolve(&base.join(path)))?
                            .map_err(|e| failure(e.to_string()))?;
                        let text = resolved
                            .to_str()
                            .ok_or_else(|| failure("Non-UTF-8 paths are unsupported"))?;
                        Ok(self.allocate(Object::String(text.into())))
                    }),
                    "sleepMilliseconds:" => answer!(1, {
                        let millis = Self::integer(&arguments[0])?;
                        if !(0..=300_000).contains(&millis) {
                            return Err(failure("Delay must be 0..300000 milliseconds"));
                        }
                        self.without_heap(|| {
                            std::thread::sleep(Duration::from_millis(millis as u64))
                        })?;
                        Ok(receiver.clone())
                    }),
                    _ => {}
                }
            }
        }
        let Value::Reference(id) = receiver else {
            return None;
        };
        match &self.heap.objects[*id] {
            Object::Stdout | Object::Stderr => {
                let stderr = matches!(self.heap.objects[*id], Object::Stderr);
                let bytes = match selector {
                    "nextPutAll:" if arguments.len() == 1 => Some(match &arguments[0] {
                        Value::Reference(value)
                            if matches!(self.heap.objects[*value], Object::Bytes(..)) =>
                        {
                            let Object::Bytes(bytes, _) = &self.heap.objects[*value] else {
                                unreachable!()
                            };
                            Ok(bytes.clone())
                        }
                        _ => self.string(&arguments[0]).map(String::into_bytes),
                    }),
                    "lf" if arguments.is_empty() => Some(Ok(vec![b'\n'])),
                    "flush" if arguments.is_empty() => Some(Ok(vec![])),
                    _ => None,
                };
                if let Some(bytes) = bytes {
                    return Some((|| -> Answer {
                        let bytes = bytes?;
                        self.without_heap(|| -> std::io::Result<()> {
                            let mut output: Box<dyn Write> = if stderr {
                                Box::new(std::io::stderr())
                            } else {
                                Box::new(std::io::stdout())
                            };
                            output.write_all(&bytes)?;
                            if selector == "flush" {
                                output.flush()?;
                            }
                            Ok(())
                        })?
                        .map_err(|e| failure(e.to_string()))?;
                        Ok(receiver.clone())
                    })());
                }
            }
            Object::FileReference(path) if selector == "exists" => {
                let path = path.clone();
                answer!(0, {
                    let exists = self
                        .without_heap(|| path.try_exists())?
                        .map_err(|e| failure(e.to_string()))?;
                    Ok(Value::Boolean(exists))
                })
            }
            _ => {}
        }
        None
    }
}
