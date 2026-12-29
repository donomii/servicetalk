//! Native socket boundary; service routing and lifecycle run as Smalltalk.
use super::*;
use crate::http::server::{Listener, RequestError};
use std::time::Duration;

impl Runtime {
    pub(super) fn server_primitive(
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
            if self.heap.globals.get("STHttpTransport") == Some(class)
                && selector == "listenOn:maximum:"
            {
                answer!(2, {
                    let port = u16::try_from(Self::integer(&arguments[0])?)
                        .map_err(|_| failure("Invalid port"))?;
                    let maximum = usize::try_from(Self::integer(&arguments[1])?)
                        .map_err(|_| failure("Invalid connection limit"))?;
                    let listener =
                        Listener::bind(port, maximum).map_err(|e| failure(e.to_string()))?;
                    Ok(self.allocate(Object::HttpListener(listener)))
                });
            }
        }
        let Value::Reference(id) = receiver else {
            return None;
        };
        match &self.heap.objects[*id] {
            Object::HttpListener(listener) => {
                let listener = Arc::clone(listener);
                match selector {
                    "accept" => answer!(0, {
                        let connection = self
                            .without_heap(|| listener.accept())?
                            .map_err(|e| failure(e.to_string()))?;
                        self.steps = 0; // Each accepted request starts a fresh server turn.
                        Ok(connection
                            .map(|connection| self.allocate(Object::HttpConnection(connection)))
                            .unwrap_or(Value::Nil))
                    }),
                    "close" => answer!(0, {
                        listener.close();
                        Ok(receiver.clone())
                    }),
                    _ => {}
                }
            }
            Object::HttpConnection(connection) => {
                let connection = Arc::clone(connection);
                match selector {
                    "request" => answer!(0, {
                        let request = self.without_heap(|| {
                            match connection.read_request(Duration::from_secs(2)) {
                                Ok(request) => Some(request),
                                Err(error) => {
                                    let _ = connection.reject(&error);
                                    None
                                }
                            }
                        })?;
                        let Some(request) = request else {
                            return Ok(Value::Nil);
                        };
                        let target = self.allocate(Object::String(request.target));
                        let object = self.send(
                            Value::Class(self.heap.globals["ZnRequest"]),
                            "method:url:",
                            vec![Value::Symbol(request.method), target],
                            None,
                        )?;
                        if let Some(body) = request.body {
                            let body = self.allocate(Object::String(body));
                            let entity = self.send(
                                Value::Class(self.heap.globals["ZnEntity"]),
                                "json:",
                                vec![body],
                                None,
                            )?;
                            self.send(object.clone(), "entity:", vec![entity], None)?;
                        }
                        Ok(object)
                    }),
                    "respond:" => answer!(1, {
                        let status = self.send(arguments[0].clone(), "code", vec![], None)?;
                        let status = u16::try_from(Self::integer(&status)?)
                            .map_err(|_| failure("Invalid response status"))?;
                        let body = self.send(arguments[0].clone(), "contents", vec![], None)?;
                        let body = self.string(&body)?;
                        self.without_heap(|| {
                            connection.respond(status, &body, Duration::from_secs(2))
                        })?
                        .map_err(|e| failure(e.to_string()))?;
                        Ok(receiver.clone())
                    }),
                    "fail" => answer!(0, {
                        let error = RequestError {
                            status: 500,
                            message: "Service request failed",
                        };
                        self.without_heap(|| connection.reject(&error))?
                            .map_err(|e| failure(e.to_string()))?;
                        Ok(receiver.clone())
                    }),
                    "close" => answer!(0, {
                        connection.close();
                        Ok(receiver.clone())
                    }),
                    _ => {}
                }
            }
            _ => {}
        }
        None
    }
}
