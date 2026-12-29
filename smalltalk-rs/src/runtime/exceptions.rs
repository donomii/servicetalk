//! Dynamic, abortive Smalltalk handlers. A handler runs at the signal point,
//! before protected activations unwind; `ensure:` then runs during propagation.

use super::*;

impl Runtime {
    pub(super) fn catch_fault(&mut self, answer: Answer) -> Answer {
        match answer {
            Err(Signal::Error(error)) => {
                // Execution faults become ordinary Error instances once. Keep
                // unhandled exceptions and interpreter limits separate so they
                // cannot be signalled repeatedly while unwinding Rust frames.
                let Some(&class) = self.heap.globals.get("Error") else {
                    return Err(Signal::Error(error)); // bootstrap/compile failure
                };
                let message = self.allocate(Object::String(error.0));
                let mut slots = vec![Value::Nil; self.heap.classes[class].slots.len()];
                let index = self.heap.classes[class]
                    .slots
                    .iter()
                    .position(|s| s == "messageText")
                    .expect("embedded Exception messageText slot");
                slots[index] = message;
                let exception = self.allocate(Object::Instance { class, slots });
                self.raise_exception(exception)
            }
            other => other,
        }
    }

    pub(super) fn on_do(&mut self, protected: Value, filter: Value, action: Value) -> Answer {
        let Value::Class(class) = filter else {
            return Err(failure("Expected exception class"));
        };
        if !self.inherits(class, self.heap.globals["Exception"]) {
            return Err(failure("Expected Exception subclass"));
        }
        let id = self.next_handler;
        self.next_handler += 1;
        self.handlers.push(Handler {
            id,
            class,
            action,
            enabled: true,
        });
        let answer = self.block(protected, vec![]);
        let answer = self.catch_fault(answer);
        let handler = self.handlers.pop().expect("active exception handler");
        debug_assert_eq!(handler.id, id);
        match answer {
            Err(Signal::Handled(target, value)) if target == id => Ok(value),
            other => other,
        }
    }

    pub(super) fn raise_exception(&mut self, exception: Value) -> Answer {
        self.tick()?;
        let class = self.class_of(&exception);
        if !self.inherits(class, self.heap.globals["Exception"])
            || matches!(exception, Value::Class(_))
        {
            return Err(failure("Expected exception instance"));
        }
        let index = self
            .handlers
            .iter()
            .rposition(|handler| handler.enabled && self.inherits(class, handler.class));
        let Some(index) = index else {
            let message = self.send(exception, "messageText", vec![], None)?;
            return Err(Signal::Unhandled(RuntimeError(
                self.string(&message)
                    .unwrap_or_else(|_| "Invalid exception messageText".into()),
            )));
        };
        let id = self.handlers[index].id;
        let action = self.handlers[index].action.clone();
        // A handler is outside its own protection. Also suspend inner handlers
        // skipped while searching, including while `pass` invokes an outer one.
        let enabled: Vec<_> = self.handlers[index..].iter().map(|h| h.enabled).collect();
        for handler in &mut self.handlers[index..] {
            handler.enabled = false;
        }
        let answer = self.cull(action, exception);
        let answer = self.catch_fault(answer);
        for (handler, enabled) in self.handlers[index..].iter_mut().zip(enabled) {
            handler.enabled = enabled;
        }
        match answer {
            Ok(value) => Err(Signal::Handled(id, value)),
            other => other,
        }
    }
}
