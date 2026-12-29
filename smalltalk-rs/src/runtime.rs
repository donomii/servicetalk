//! Original Smalltalk execution. One process owns the shared arena at a time;
//! standard-library threads preserve suspended interpreter stacks.

mod exceptions;
mod files;
mod host;
mod json;
mod primitives;
mod processes;
mod server;

use crate::parser::{self, Declaration, Expr, Literal, Message, Method, Sequence};
use processes::Scheduler;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::sync::Arc;

/// Values belong to the Runtime that produced them. Reference/class indices are
/// arena handles, not distributed object identities or pointers into another VM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Nil,
    Boolean(bool),
    Integer(i64),
    /// IEEE-754 binary64 bits. JSON supplies floats; source syntax/math pending.
    Float(u64),
    Character(char),
    Symbol(String),
    Reference(usize),
    Class(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeError(pub String);

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for RuntimeError {}

#[derive(Debug)]
enum Signal {
    Error(RuntimeError),
    Unhandled(RuntimeError),
    Abort(RuntimeError),
    Return(usize, Value),
    Handled(usize, Value),
    Terminate,
}
type Answer = Result<Value, Signal>;

fn failure(message: impl Into<String>) -> Signal {
    Signal::Error(RuntimeError(message.into()))
}

#[derive(Clone)]
enum Object {
    String(String),
    Array(Vec<Value>, bool), // true for read-only compiled literals
    Bytes(Vec<u8>, bool),
    Instance {
        class: usize,
        slots: Vec<Value>,
    },
    Closure {
        code: usize,
        context: Context,
    },
    Message {
        selector: String,
        arguments: Vec<Value>,
    },
    Process(usize),
    Semaphore {
        excess: usize,
        waiters: VecDeque<usize>,
    },
    Queue {
        items: VecDeque<Value>,
        waiters: VecDeque<usize>,
    },
    HttpListener(Arc<crate::http::server::Listener>),
    HttpConnection(Arc<crate::http::server::ServerConnection>),
    Stdout,
    Stderr,
    FileReference(std::path::PathBuf),
    FileStream(Arc<std::sync::Mutex<Option<std::fs::File>>>),
}

struct Class {
    name: String,
    parent: Option<usize>,
    slots: Vec<String>,
    methods: HashMap<String, usize>,
    class_methods: HashMap<String, usize>,
}

struct Environment {
    parent: Option<usize>,
    bindings: HashMap<String, (Value, bool)>, // writable temporaries / read-only arguments
}

#[derive(Clone)]
struct Context {
    environment: usize,
    receiver: Value,
    home: usize,
    lexical_class: Option<(usize, bool)>,
}

struct Handler {
    id: usize,
    class: usize,
    action: Value,
    enabled: bool,
}

#[derive(Clone)]
struct Code {
    arguments: Vec<String>,
    temporaries: Vec<String>,
    statements: Vec<usize>,
}

#[derive(Clone)]
struct Send {
    selector: String,
    arguments: Vec<usize>,
}

#[derive(Clone)]
enum Node {
    Literal(Value),
    Variable(String),
    Assign(String, usize),
    Return(usize),
    Send(usize, Send),
    Cascade(usize, Vec<Send>),
    Block(usize),
    Array(Vec<usize>),
}

#[derive(Default)]
struct Heap {
    objects: Vec<Object>,
    classes: Vec<Class>,
    globals: HashMap<String, usize>,
    environments: Vec<Environment>,
    codes: Vec<Code>,
    nodes: Vec<Node>,
    next_home: usize,
    global_values: HashMap<String, Value>,
    host_environment: HashMap<String, String>,
}

pub struct Runtime {
    heap: Heap,
    scheduler: Arc<Scheduler>,
    process: usize,
    process_value: Value,
    root: bool,
    terminating: bool,
    compilation_literals: HashMap<String, Value>,
    active_homes: HashSet<usize>,
    steps: usize,
    step_limit: usize,
    depth: usize,
    handlers: Vec<Handler>,
    next_handler: usize,
    dynamic_values: HashMap<usize, Value>,
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

impl Runtime {
    /// Override one variable in this image's environment snapshot without
    /// changing the OS environment or another runtime. Shared by its processes.
    pub fn set_environment_variable(&mut self, name: &str, value: &str) {
        self.heap.host_environment.insert(name.into(), value.into());
    }

    pub fn new() -> Self {
        Self::with_step_limit(100_000)
    }

    pub fn with_step_limit(limit: usize) -> Self {
        let mut runtime = Self {
            heap: Heap::default(),
            scheduler: Arc::new(Scheduler::new()),
            process: 0,
            process_value: Value::Nil,
            root: true,
            terminating: false,
            compilation_literals: HashMap::new(),
            active_homes: HashSet::new(),
            steps: 0,
            step_limit: 100_000,
            depth: 0,
            handlers: Vec::new(),
            next_handler: 0,
            dynamic_values: HashMap::new(),
        };
        for (name, parent) in [
            ("ProtoObject", None),
            ("Object", Some("ProtoObject")),
            ("UndefinedObject", Some("Object")),
            ("Boolean", Some("Object")),
            ("True", Some("Boolean")),
            ("False", Some("Boolean")),
            ("Number", Some("Object")),
            ("Integer", Some("Number")),
            ("SmallInteger", Some("Integer")),
            ("Float", Some("Number")),
            ("Character", Some("Object")),
            ("String", Some("Object")),
            ("Symbol", Some("String")),
            ("Array", Some("Object")),
            ("ByteArray", Some("Object")),
            ("BlockClosure", Some("Object")),
            ("Message", Some("Object")),
        ] {
            let parent = parent.map(|name| runtime.heap.globals[name]);
            runtime.add_class(name.into(), parent, Vec::new());
        }
        // Original core methods are compiled into the binary and executed by
        // this same runtime. Bootstrap is independent of the caller's budget.
        runtime
            .load_file(include_str!("core.st"))
            .expect("embedded Smalltalk core must load");
        let processor = runtime
            .eval("ProcessorScheduler new")
            .expect("embedded scheduler");
        runtime
            .heap
            .global_values
            .insert("Processor".into(), processor);
        runtime.process_value = runtime.allocate(Object::Process(0));
        let smalltalk = runtime
            .eval("SmalltalkImage new")
            .expect("embedded Smalltalk global");
        runtime
            .heap
            .global_values
            .insert("Smalltalk".into(), smalltalk);
        runtime.step_limit = limit;
        runtime.steps = 0;
        runtime
    }

    fn add_class(&mut self, name: String, parent: Option<usize>, slots: Vec<String>) -> usize {
        let id = self.heap.classes.len();
        self.heap.globals.insert(name.clone(), id);
        self.heap.classes.push(Class {
            name,
            parent,
            slots,
            methods: HashMap::new(),
            class_methods: HashMap::new(),
        });
        id
    }

    fn allocate(&mut self, object: Object) -> Value {
        let id = self.heap.objects.len();
        self.heap.objects.push(object);
        Value::Reference(id)
    }

    fn tick(&mut self) -> Result<(), Signal> {
        self.check_termination()?;
        if self.steps != 0 && self.steps.is_multiple_of(256) {
            self.reschedule(true)?;
        }
        if self.steps >= self.step_limit {
            return Err(Signal::Abort(RuntimeError(
                "Execution step limit exceeded".into(),
            )));
        }
        self.steps += 1;
        Ok(())
    }

    fn result<T>(answer: Result<T, Signal>) -> Result<T, RuntimeError> {
        answer.map_err(|signal| match signal {
            Signal::Error(error) | Signal::Unhandled(error) | Signal::Abort(error) => error,
            Signal::Return(_, _) => RuntimeError("BlockCannotReturn: inactive home".into()),
            Signal::Handled(_, _) => RuntimeError("Inactive exception handler".into()),
            Signal::Terminate => RuntimeError("Process terminated".into()),
        })
    }

    /// Parse/compile/evaluate a script. Each call gets a fresh top-level scope and
    /// execution budget, while loaded classes and captured scopes remain alive.
    pub fn eval(&mut self, source: &str) -> Result<Value, RuntimeError> {
        let body = parser::parse_script(source).map_err(|e| RuntimeError(e.to_string()))?;
        self.steps = 0;
        self.compilation_literals.clear();
        let code = Self::result(self.compile_code(&[], &body))?;
        Self::result(self.invoke_home(code, Value::Nil, vec![], None, false))
    }

    /// Install ordinary class declarations and file-in methods. This performs
    /// actual Smalltalk sends for do-its; method bodies execute only when called.
    pub fn load_file(&mut self, source: &str) -> Result<Value, RuntimeError> {
        let declarations = parser::parse_file(source).map_err(|e| RuntimeError(e.to_string()))?;
        self.steps = 0;
        Self::result(self.load_declarations(declarations))
    }

    /// Send an ordinary Smalltalk message from an embedding client. All values
    /// must belong to this runtime. Each external call receives a fresh budget.
    pub fn send_message(
        &mut self,
        receiver: &Value,
        selector: &str,
        arguments: &[Value],
    ) -> Result<Value, RuntimeError> {
        self.steps = 0;
        Self::result(self.send(receiver.clone(), selector, arguments.to_vec(), None))
    }

    fn load_declarations(&mut self, declarations: Vec<Declaration>) -> Answer {
        let mut value = Value::Nil;
        for declaration in declarations {
            match declaration {
                Declaration::DoIt(body) => {
                    self.compilation_literals.clear();
                    let code = self.compile_code(&[], &body)?;
                    value = self.invoke_home(code, Value::Nil, vec![], None, false)?;
                }
                Declaration::Methods {
                    class_name,
                    class_side,
                    methods,
                    ..
                } => {
                    let class = *self
                        .heap
                        .globals
                        .get(&class_name)
                        .ok_or_else(|| failure(format!("Unknown class {class_name}")))?;
                    for Method {
                        selector,
                        arguments,
                        body,
                    } in methods
                    {
                        self.compilation_literals.clear();
                        let code = self.compile_code(&arguments, &body)?;
                        let target = if class_side {
                            &mut self.heap.classes[class].class_methods
                        } else {
                            &mut self.heap.classes[class].methods
                        };
                        target.insert(selector, code);
                    }
                    value = Value::Nil;
                }
            }
        }
        Ok(value)
    }

    fn compile_code(&mut self, arguments: &[String], body: &Sequence) -> Result<usize, Signal> {
        let mut seen = HashSet::new();
        for name in arguments.iter().chain(&body.temporaries) {
            if matches!(
                name.as_str(),
                "self" | "super" | "thisContext" | "true" | "false" | "nil"
            ) || !seen.insert(name)
            {
                return Err(failure(format!("Invalid or duplicate binding {name}")));
            }
        }
        let statements = body
            .statements
            .iter()
            .map(|expr| self.compile(expr))
            .collect::<Result<_, _>>()?;
        let id = self.heap.codes.len();
        self.heap.codes.push(Code {
            arguments: arguments.to_vec(),
            temporaries: body.temporaries.clone(),
            statements,
        });
        Ok(id)
    }

    fn compile_send(&mut self, message: &Message) -> Result<Send, Signal> {
        Ok(Send {
            selector: message.selector.clone(),
            arguments: message
                .arguments
                .iter()
                .map(|arg| self.compile(arg))
                .collect::<Result<_, _>>()?,
        })
    }

    fn compile(&mut self, expr: &Expr) -> Result<usize, Signal> {
        let node = match expr {
            Expr::Literal(literal) => Node::Literal(self.literal(literal)?),
            Expr::Variable(name) => Node::Variable(name.clone()),
            Expr::Assign(name, value) => {
                if matches!(name.as_str(), "self" | "super" | "thisContext") {
                    return Err(failure("Cannot assign a pseudo-variable"));
                }
                Node::Assign(name.clone(), self.compile(value)?)
            }
            Expr::Return(value) => Node::Return(self.compile(value)?),
            Expr::Send(receiver, message) => {
                Node::Send(self.compile(receiver)?, self.compile_send(message)?)
            }
            Expr::Cascade(receiver, messages) => Node::Cascade(
                self.compile(receiver)?,
                messages
                    .iter()
                    .map(|m| self.compile_send(m))
                    .collect::<Result<_, _>>()?,
            ),
            Expr::Block(arguments, body) => Node::Block(self.compile_code(arguments, body)?),
            Expr::Array(items) => Node::Array(
                items
                    .iter()
                    .map(|expr| self.compile(expr))
                    .collect::<Result<_, _>>()?,
            ),
        };
        let id = self.heap.nodes.len();
        self.heap.nodes.push(node);
        Ok(id)
    }

    fn literal(&mut self, literal: &Literal) -> Answer {
        let key = literal.to_json();
        if let Some(value) = self.compilation_literals.get(&key) {
            return Ok(value.clone());
        }
        let value = self.literal_inner(literal)?;
        self.compilation_literals.insert(key, value.clone());
        Ok(value)
    }

    fn literal_inner(&mut self, literal: &Literal) -> Answer {
        Ok(match literal {
            Literal::FloatBits(bits) => Value::Float(*bits),
            Literal::Nil => Value::Nil,
            Literal::Boolean(b) => Value::Boolean(*b),
            Literal::Integer(n) => Value::Integer(
                n.parse()
                    .map_err(|_| failure("Integer outside supported signed 64-bit range"))?,
            ),
            Literal::Character(c) => Value::Character(*c),
            Literal::Symbol(s) => Value::Symbol(s.clone()),
            Literal::String(s) => self.allocate(Object::String(s.clone())),
            Literal::Array(items) => {
                let values = items
                    .iter()
                    .map(|item| self.literal(item))
                    .collect::<Result<_, _>>()?;
                self.allocate(Object::Array(values, true))
            }
            Literal::Bytes(bytes) => self.allocate(Object::Bytes(bytes.clone(), true)),
        })
    }

    fn invoke_home(
        &mut self,
        code: usize,
        receiver: Value,
        arguments: Vec<Value>,
        lexical_class: Option<(usize, bool)>,
        method: bool,
    ) -> Answer {
        let home = self.heap.next_home;
        self.heap.next_home += 1;
        self.active_homes.insert(home);
        let context = Context {
            environment: 0,
            receiver: receiver.clone(),
            home,
            lexical_class,
        };
        let result = self.invoke_code(code, arguments, context, None);
        self.active_homes.remove(&home);
        match result {
            Ok(_) if method => Ok(receiver), // Implicit method return is self.
            Err(Signal::Return(target, value)) if target == home => Ok(value),
            other => other,
        }
    }

    fn invoke_code(
        &mut self,
        code: usize,
        arguments: Vec<Value>,
        mut context: Context,
        parent: Option<usize>,
    ) -> Answer {
        self.tick()?;
        let code = self.heap.codes[code].clone();
        if code.arguments.len() != arguments.len() {
            return Err(failure("Wrong argument count"));
        }
        let mut bindings = HashMap::new();
        for (name, value) in code.arguments.into_iter().zip(arguments) {
            bindings.insert(name, (value, false));
        }
        for name in code.temporaries {
            bindings.insert(name, (Value::Nil, true));
        }
        context.environment = self.heap.environments.len();
        self.heap
            .environments
            .push(Environment { parent, bindings });
        let mut value = Value::Nil;
        for node in code.statements {
            value = self.eval_node(node, &context)?;
        }
        Ok(value)
    }

    fn eval_node(&mut self, node: usize, context: &Context) -> Answer {
        self.tick()?;
        if self.depth >= 256 {
            return Err(Signal::Abort(RuntimeError(
                "Execution nesting limit exceeded".into(),
            )));
        }
        self.depth += 1;
        let answer = self.eval_node_inner(node, context);
        self.depth -= 1;
        self.catch_fault(answer)
    }

    fn eval_node_inner(&mut self, node: usize, context: &Context) -> Answer {
        match self.heap.nodes[node].clone() {
            Node::Literal(value) => Ok(value),
            Node::Variable(name) => self.read(&name, context),
            Node::Assign(name, node) => {
                let value = self.eval_node(node, context)?;
                self.write(&name, value.clone(), context)?;
                Ok(value)
            }
            Node::Return(node) => {
                let value = self.eval_node(node, context)?;
                if !self.active_homes.contains(&context.home) {
                    return Err(failure("BlockCannotReturn: inactive home"));
                }
                Err(Signal::Return(context.home, value))
            }
            Node::Block(code) => Ok(self.allocate(Object::Closure {
                code,
                context: context.clone(),
            })),
            Node::Array(items) => {
                let values = items
                    .into_iter()
                    .map(|node| self.eval_node(node, context))
                    .collect::<Result<_, _>>()?;
                Ok(self.allocate(Object::Array(values, false)))
            }
            Node::Send(receiver_node, message) => {
                let receiver = self.eval_node(receiver_node, context)?;
                self.eval_send(receiver_node, receiver, &message, context)
            }
            Node::Cascade(receiver_node, messages) => {
                let receiver = self.eval_node(receiver_node, context)?;
                let mut result = Value::Nil;
                for message in messages {
                    result = self.eval_send(receiver_node, receiver.clone(), &message, context)?;
                }
                Ok(result)
            }
        }
    }

    fn eval_send(
        &mut self,
        receiver_node: usize,
        receiver: Value,
        message: &Send,
        context: &Context,
    ) -> Answer {
        let arguments = message
            .arguments
            .iter()
            .map(|node| self.eval_node(*node, context))
            .collect::<Result<_, _>>()?;
        let start = if matches!(&self.heap.nodes[receiver_node], Node::Variable(name) if name == "super")
        {
            let (class, side) = context
                .lexical_class
                .ok_or_else(|| failure("super requires a method context"))?;
            Some((
                self.heap.classes[class]
                    .parent
                    .ok_or_else(|| failure("No superclass"))?,
                side,
            ))
        } else {
            None
        };
        self.send(receiver, &message.selector, arguments, start)
    }

    fn read(&self, name: &str, context: &Context) -> Answer {
        if name == "self" || name == "super" {
            return Ok(context.receiver.clone());
        }
        let mut environment = Some(context.environment);
        while let Some(id) = environment {
            if let Some((value, _)) = self.heap.environments[id].bindings.get(name) {
                return Ok(value.clone());
            }
            environment = self.heap.environments[id].parent;
        }
        if let Value::Reference(id) = context.receiver {
            if let Object::Instance { class, slots } = &self.heap.objects[id] {
                if let Some(index) = self.heap.classes[*class]
                    .slots
                    .iter()
                    .position(|slot| slot == name)
                {
                    return Ok(slots[index].clone());
                }
            }
        }
        if let Some(value) = self.heap.global_values.get(name) {
            return Ok(value.clone());
        }
        self.heap
            .globals
            .get(name)
            .map(|id| Value::Class(*id))
            .ok_or_else(|| failure(format!("Unknown variable {name}")))
    }

    fn write(&mut self, name: &str, value: Value, context: &Context) -> Result<(), Signal> {
        let mut environment = Some(context.environment);
        while let Some(id) = environment {
            if let Some((binding, writable)) = self.heap.environments[id].bindings.get_mut(name) {
                if !*writable {
                    return Err(failure("Cannot assign a method or block argument"));
                }
                *binding = value;
                return Ok(());
            }
            environment = self.heap.environments[id].parent;
        }
        if let Value::Reference(id) = context.receiver {
            if let Object::Instance { class, slots } = &mut self.heap.objects[id] {
                if let Some(index) = self.heap.classes[*class]
                    .slots
                    .iter()
                    .position(|slot| slot == name)
                {
                    slots[index] = value;
                    return Ok(());
                }
            }
        }
        Err(failure(format!("Cannot assign undeclared variable {name}")))
    }

    fn class_of(&self, value: &Value) -> usize {
        let name = match value {
            Value::Nil => "UndefinedObject",
            Value::Boolean(true) => "True",
            Value::Boolean(false) => "False",
            Value::Integer(_) => "SmallInteger",
            Value::Float(_) => "Float",
            Value::Character(_) => "Character",
            Value::Symbol(_) => "Symbol",
            Value::Class(id) => return *id,
            Value::Reference(id) => match &self.heap.objects[*id] {
                Object::Instance { class, .. } => return *class,
                Object::String(_) => "String",
                Object::Array(_, _) => "Array",
                Object::Bytes(_, _) => "ByteArray",
                Object::Closure { .. } => "BlockClosure",
                Object::Message { .. } => "Message",
                Object::Process(_) => "Process",
                Object::Semaphore { .. } => "Semaphore",
                Object::Queue { .. } => "SharedQueue",
                Object::HttpListener(_) => "STHttpListener",
                Object::HttpConnection(_) => "STHttpConnection",
                Object::Stdout | Object::Stderr => "STOutput",
                Object::FileReference(_) => "FileReference",
                Object::FileStream(_) => "STBinaryFileStream",
            },
        };
        self.heap.globals[name]
    }

    fn lookup(&self, class: usize, side: bool, selector: &str) -> Option<(usize, usize)> {
        let mut next = Some(class);
        while let Some(id) = next {
            let methods = if side {
                &self.heap.classes[id].class_methods
            } else {
                &self.heap.classes[id].methods
            };
            if let Some(code) = methods.get(selector) {
                return Some((id, *code));
            }
            next = self.heap.classes[id].parent;
        }
        None
    }

    fn send(
        &mut self,
        receiver: Value,
        selector: &str,
        arguments: Vec<Value>,
        start: Option<(usize, bool)>,
    ) -> Answer {
        let answer = self.send_inner(receiver, selector, arguments, start);
        self.catch_fault(answer)
    }

    fn send_inner(
        &mut self,
        receiver: Value,
        selector: &str,
        arguments: Vec<Value>,
        start: Option<(usize, bool)>,
    ) -> Answer {
        self.tick()?;
        let (class, side) = start.unwrap_or((
            self.class_of(&receiver),
            matches!(receiver, Value::Class(_)),
        ));
        if let Some((defining_class, code)) = self.lookup(class, side, selector) {
            return self.invoke_home(
                code,
                receiver,
                arguments,
                Some((defining_class, side)),
                true,
            );
        }
        if let Some(result) = self.primitive(receiver.clone(), selector, &arguments) {
            return result;
        }
        if selector != "doesNotUnderstand:" {
            if let Some((defining_class, code)) =
                self.lookup(self.class_of(&receiver), side, "doesNotUnderstand:")
            {
                let message = self.allocate(Object::Message {
                    selector: selector.into(),
                    arguments,
                });
                return self.invoke_home(
                    code,
                    receiver,
                    vec![message],
                    Some((defining_class, side)),
                    true,
                );
            }
        }
        Err(failure(format!(
            "MessageNotUnderstood: {}>>{selector}",
            self.heap.classes[class].name
        )))
    }

    fn block(&mut self, value: Value, arguments: Vec<Value>) -> Answer {
        let Value::Reference(id) = value else {
            return Err(failure("Expected block"));
        };
        let Object::Closure { code, context } = self.heap.objects[id].clone() else {
            return Err(failure("Expected block"));
        };
        let parent = Some(context.environment);
        self.invoke_code(code, arguments, context, parent)
    }

    fn integer(value: &Value) -> Result<i64, Signal> {
        if let Value::Integer(n) = value {
            Ok(*n)
        } else {
            Err(failure("Expected integer"))
        }
    }

    fn string(&self, value: &Value) -> Result<String, Signal> {
        match value {
            Value::Symbol(s) => Ok(s.clone()),
            Value::Reference(id) => match &self.heap.objects[*id] {
                Object::String(s) => Ok(s.clone()),
                _ => Err(failure("Expected string")),
            },
            _ => Err(failure("Expected string")),
        }
    }

    fn array(&self, value: &Value) -> Result<Vec<Value>, Signal> {
        if let Value::Reference(id) = value {
            if let Object::Array(values, _) = &self.heap.objects[*id] {
                return Ok(values.clone());
            }
        }
        Err(failure("Expected array"))
    }

    fn literal_result(
        &self,
        value: &Value,
        seen: &mut HashSet<usize>,
    ) -> Result<Literal, RuntimeError> {
        Ok(match value {
            Value::Nil => Literal::Nil,
            Value::Boolean(b) => Literal::Boolean(*b),
            Value::Integer(n) => Literal::Integer(n.to_string()),
            Value::Float(bits) => Literal::FloatBits(*bits),
            Value::Character(c) => Literal::Character(*c),
            Value::Symbol(s) => Literal::Symbol(s.clone()),
            Value::Reference(id) => {
                if !seen.insert(*id) {
                    return Err(RuntimeError("Cannot encode cyclic result".into()));
                }
                let literal = match &self.heap.objects[*id] {
                    Object::String(s) => Literal::String(s.clone()),
                    Object::Bytes(bytes, _) => Literal::Bytes(bytes.clone()),
                    Object::Array(values, _) => Literal::Array(
                        values
                            .iter()
                            .map(|v| self.literal_result(v, seen))
                            .collect::<Result<_, _>>()?,
                    ),
                    _ => {
                        return Err(RuntimeError(
                            "Result is not a serializable literal value".into(),
                        ))
                    }
                };
                seen.remove(id);
                literal
            }
            Value::Class(_) => {
                return Err(RuntimeError(
                    "Result is not a serializable literal value".into(),
                ))
            }
        })
    }

    /// Tagged value JSON for inspection/differential tests, not the HTTP envelope.
    pub fn value_json(&self, value: &Value) -> Result<String, RuntimeError> {
        Ok(self.literal_result(value, &mut HashSet::new())?.to_json())
    }
}
