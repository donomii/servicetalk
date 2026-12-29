//! Original stack-preserving process scheduler. Threads never access the arena
//! concurrently: ownership moves at waits, yields and interpreter safe points.

use super::*;
use std::sync::{Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Running,
    Ready,
    Waiting,
    External,
    Finished,
}

struct Entry {
    status: Status,
    priority: i64,
    cancel: bool,
    deadline: Option<Instant>,
    timed_out: bool,
    joiners: Vec<usize>,
    error: Option<RuntimeError>,
}
impl Entry {
    fn new(priority: i64, status: Status) -> Self {
        Self {
            status,
            priority,
            cancel: false,
            deadline: None,
            timed_out: false,
            joiners: Vec::new(),
            error: None,
        }
    }
}

struct State {
    heap: Option<Heap>,
    entries: Vec<Entry>,
    ready: VecDeque<usize>,
    handles: Vec<JoinHandle<()>>,
    shutdown: bool,
}
impl State {
    fn wake(&mut self, id: usize) -> bool {
        let entry = &mut self.entries[id];
        if entry.status != Status::Waiting {
            return false;
        }
        entry.status = Status::Ready;
        entry.deadline = None;
        self.ready.push_back(id);
        true
    }
    fn timers(&mut self) {
        let now = Instant::now();
        for id in 0..self.entries.len() {
            if self.entries[id].deadline.is_some_and(|time| time <= now) && self.wake(id) {
                self.entries[id].timed_out = true;
            }
        }
    }
    fn next(&self) -> Option<usize> {
        // First ready process at the highest priority; FIFO within a priority.
        let priority = self
            .ready
            .iter()
            .map(|id| self.entries[*id].priority)
            .max()?;
        self.ready
            .iter()
            .position(|id| self.entries[*id].priority == priority)
    }
}

pub(super) struct Scheduler {
    state: Mutex<State>,
    changed: Condvar,
}
impl Scheduler {
    pub(super) fn new() -> Self {
        Self {
            state: Mutex::new(State {
                heap: None,
                entries: vec![Entry::new(40, Status::Running)],
                ready: VecDeque::new(),
                handles: Vec::new(),
                shutdown: false,
            }),
            changed: Condvar::new(),
        }
    }
}

impl Runtime {
    pub(super) fn check_termination(&mut self) -> Result<(), Signal> {
        if !self.terminating && self.scheduler.state.lock().unwrap().entries[self.process].cancel {
            self.terminating = true;
            return Err(Signal::Terminate);
        }
        Ok(())
    }

    // A parked Runtime owns an empty Heap. No code outside this method executes
    // until it has reacquired the sole arena from the scheduler.
    fn handoff(&mut self, deadline: Option<Instant>, waiting: bool) -> Result<bool, Signal> {
        let scheduler = Arc::clone(&self.scheduler);
        let mut state = scheduler.state.lock().unwrap();
        if waiting && state.shutdown {
            return Err(Signal::Abort(RuntimeError(
                "Runtime shutdown cannot block".into(),
            )));
        }
        debug_assert!(state.heap.is_none());
        let entry = &mut state.entries[self.process];
        entry.status = if waiting {
            Status::Waiting
        } else {
            Status::Ready
        };
        entry.deadline = deadline;
        entry.timed_out = false;
        if !waiting {
            state.ready.push_back(self.process);
        }
        state.heap = Some(std::mem::take(&mut self.heap));
        scheduler.changed.notify_all();
        loop {
            state.timers();
            if let Some(position) = state.next() {
                if state.heap.is_some() && state.ready[position] == self.process {
                    state.ready.remove(position);
                    self.heap = state.heap.take().unwrap();
                    let entry = &mut state.entries[self.process];
                    entry.status = Status::Running;
                    let timed_out = entry.timed_out;
                    // A blocked worker gets a fresh turn budget, not an ever
                    // growing lifetime counter. Ordinary yields don't reset it.
                    if waiting {
                        self.steps = 0;
                    }
                    return Ok(timed_out);
                }
            }
            state = if let Some(time) = state.entries.iter().filter_map(|e| e.deadline).min() {
                scheduler
                    .changed
                    .wait_timeout(state, time.saturating_duration_since(Instant::now()))
                    .unwrap()
                    .0
            } else {
                scheduler.changed.wait(state).unwrap()
            };
        }
    }

    pub(super) fn reschedule(&mut self, explicit_yield: bool) -> Result<(), Signal> {
        self.check_termination()?;
        let should_yield = {
            let mut state = self.scheduler.state.lock().unwrap();
            state.timers();
            state.next().is_some_and(|position| {
                let other = state.entries[state.ready[position]].priority;
                let current = state.entries[self.process].priority;
                other > current || (explicit_yield && other == current)
            })
        };
        if should_yield {
            self.handoff(None, false)?;
            self.check_termination()?;
        }
        Ok(())
    }

    fn acquire_child(&mut self) {
        let scheduler = Arc::clone(&self.scheduler);
        let mut state = scheduler.state.lock().unwrap();
        loop {
            state.timers();
            if let Some(position) = state.next() {
                if state.heap.is_some() && state.ready[position] == self.process {
                    state.ready.remove(position);
                    self.heap = state.heap.take().unwrap();
                    state.entries[self.process].status = Status::Running;
                    return;
                }
            }
            state = scheduler.changed.wait(state).unwrap();
        }
    }

    pub(super) fn without_heap<T>(&mut self, operation: impl FnOnce() -> T) -> Result<T, Signal> {
        self.check_termination()?;
        {
            let mut state = self.scheduler.state.lock().unwrap();
            state.entries[self.process].status = Status::External;
            state.heap = Some(std::mem::take(&mut self.heap));
            self.scheduler.changed.notify_all();
        }
        // Restore ownership even if a native operation panics, before the child
        // fault boundary or root unwinding can inspect or release the arena.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation));
        {
            let mut state = self.scheduler.state.lock().unwrap();
            state.entries[self.process].status = Status::Ready;
            state.ready.push_back(self.process);
            self.scheduler.changed.notify_all();
        }
        self.acquire_child();
        match result {
            Ok(value) => {
                self.check_termination()?;
                Ok(value)
            }
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }

    fn fork_process(&mut self, block: Value, priority: i64) -> Answer {
        // Completed host threads must be joined during a long-running server,
        // even though Smalltalk process records remain in the arena until GC.
        let finished: Vec<_> = {
            let mut state = self.scheduler.state.lock().unwrap();
            state
                .handles
                .extract_if(.., |handle| handle.is_finished())
                .collect()
        };
        for handle in finished {
            let _ = handle.join();
        }
        if !(1..=80).contains(&priority) {
            return Err(failure("Process priority must be 1..80"));
        }
        if self.block_arity(&block)? != 0 {
            return Err(failure("Fork requires a zero-argument block"));
        }
        let id = {
            let mut state = self.scheduler.state.lock().unwrap();
            if state.shutdown {
                return Err(Signal::Abort(RuntimeError(
                    "Runtime is shutting down".into(),
                )));
            }
            if state
                .entries
                .iter()
                .filter(|e| e.status != Status::Finished)
                .count()
                >= 128
            {
                return Err(failure("Live process limit exceeded (128)"));
            }
            let id = state.entries.len();
            state.entries.push(Entry::new(priority, Status::Ready));
            state.ready.push_back(id);
            id
        };
        let value = self.allocate(Object::Process(id));
        let mut child = Runtime {
            heap: Heap::default(),
            scheduler: Arc::clone(&self.scheduler),
            process: id,
            process_value: value.clone(),
            root: false,
            terminating: false,
            compilation_literals: HashMap::new(),
            active_homes: HashSet::new(),
            steps: 0,
            step_limit: self.step_limit,
            depth: 0,
            handlers: Vec::new(),
            next_handler: 0,
            dynamic_values: HashMap::new(),
        };
        let handle = thread::Builder::new()
            .name(format!("smalltalk-rs-{id}"))
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                child.acquire_child();
                let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    child.check_termination()?;
                    child.block(block, vec![])
                }));
                let error = match answer {
                    Ok(Ok(_)) | Ok(Err(Signal::Terminate)) => None,
                    Ok(Err(signal)) => Runtime::result::<Value>(Err(signal)).err(),
                    Err(_) => Some(RuntimeError("Interpreter process panicked".into())),
                };
                let mut state = child.scheduler.state.lock().unwrap();
                state.heap = Some(std::mem::take(&mut child.heap));
                state.entries[id].status = Status::Finished;
                state.entries[id].error = error;
                let joiners = std::mem::take(&mut state.entries[id].joiners);
                for waiter in joiners {
                    state.wake(waiter);
                }
                child.scheduler.changed.notify_all();
            });
        match handle {
            Ok(handle) => self.scheduler.state.lock().unwrap().handles.push(handle),
            Err(error) => {
                let mut state = self.scheduler.state.lock().unwrap();
                state.ready.retain(|each| *each != id);
                state.entries[id].status = Status::Finished;
                return Err(failure(format!("Cannot start process: {error}")));
            }
        }
        self.reschedule(false)?;
        Ok(value)
    }

    fn terminate_process(&mut self, id: usize) -> Result<(), Signal> {
        if id == self.process {
            self.terminating = true;
            return Err(Signal::Terminate);
        }
        {
            let mut state = self.scheduler.state.lock().unwrap();
            if state.entries[id].status == Status::Finished {
                return Ok(());
            }
            state.entries[id].cancel = true;
            state.wake(id);
            state.entries[id].joiners.push(self.process);
        }
        self.handoff(None, true)?;
        self.check_termination()
    }

    fn semaphore_signal(&mut self, id: usize) -> Answer {
        let Object::Semaphore { excess, waiters } = &mut self.heap.objects[id] else {
            unreachable!()
        };
        let mut state = self.scheduler.state.lock().unwrap();
        let mut delivered = false;
        while let Some(waiter) = waiters.pop_front() {
            if state.wake(waiter) {
                delivered = true;
                break;
            }
        }
        if !delivered {
            *excess = excess
                .checked_add(1)
                .ok_or_else(|| failure("Semaphore count overflow"))?;
        }
        self.scheduler.changed.notify_all();
        drop(state);
        self.reschedule(false)?;
        Ok(Value::Reference(id))
    }

    fn semaphore_wait(&mut self, id: usize, timeout: Option<Duration>) -> Answer {
        let Object::Semaphore { excess, waiters } = &mut self.heap.objects[id] else {
            unreachable!()
        };
        if *excess > 0 {
            *excess -= 1;
            return Ok(if timeout.is_some() {
                Value::Boolean(false)
            } else {
                Value::Reference(id)
            });
        }
        waiters.push_back(self.process);
        let result = self.handoff(timeout.map(|time| Instant::now() + time), true);
        let Object::Semaphore { waiters, .. } = &mut self.heap.objects[id] else {
            unreachable!()
        };
        let still_waiting = waiters.contains(&self.process);
        waiters.retain(|each| *each != self.process);
        let timed_out = result?;
        if let Err(signal) = self.check_termination() {
            // A signal reserved for a process cancelled before wait returns must
            // remain available to another waiter, especially for critical:.
            if !still_waiting && !timed_out {
                self.semaphore_signal(id)?;
            }
            return Err(signal);
        }
        Ok(if timeout.is_some() {
            Value::Boolean(timed_out)
        } else {
            Value::Reference(id)
        })
    }

    fn queue_next(&mut self, id: usize) -> Answer {
        loop {
            let Object::Queue { items, waiters } = &mut self.heap.objects[id] else {
                unreachable!()
            };
            if !items.is_empty() && (waiters.is_empty() || waiters.front() == Some(&self.process)) {
                if waiters.front() == Some(&self.process) {
                    waiters.pop_front();
                }
                let value = items.pop_front().unwrap();
                if !items.is_empty() {
                    if let Some(next) = waiters.front() {
                        self.scheduler.state.lock().unwrap().wake(*next);
                    }
                }
                self.steps = 0; // A dequeued work item is a new process turn.
                return Ok(value);
            }
            if !waiters.contains(&self.process) {
                waiters.push_back(self.process);
            }
            let result = self.handoff(None, true);
            if let Err(signal) = result.and_then(|_| self.check_termination()) {
                let Object::Queue { items, waiters } = &mut self.heap.objects[id] else {
                    unreachable!()
                };
                waiters.retain(|each| *each != self.process);
                if !items.is_empty() {
                    if let Some(next) = waiters.front() {
                        self.scheduler.state.lock().unwrap().wake(*next);
                    }
                }
                return Err(signal);
            }
        }
    }

    /// Unhandled child faults are retained for embedding diagnostics, not thrown
    /// into an unrelated process's dynamically active exception handler.
    pub fn process_failures(&self) -> Vec<(usize, RuntimeError)> {
        self.scheduler
            .state
            .lock()
            .unwrap()
            .entries
            .iter()
            .enumerate()
            .filter_map(|(id, entry)| entry.error.clone().map(|error| (id, error)))
            .collect()
    }

    pub(super) fn process_primitive(
        &mut self,
        receiver: &Value,
        selector: &str,
        arguments: &[Value],
    ) -> Option<Answer> {
        if let Value::Class(class) = receiver {
            if self
                .heap
                .globals
                .get("DynamicVariable")
                .is_some_and(|base| self.inherits(*class, *base))
            {
                return match (selector, arguments) {
                    ("value", []) => Some(Ok(self
                        .dynamic_values
                        .get(class)
                        .cloned()
                        .unwrap_or(Value::Nil))),
                    ("value:during:", [value, block]) => {
                        let old = self.dynamic_values.insert(*class, value.clone());
                        let result = self.block(block.clone(), vec![]);
                        match old {
                            Some(previous) => {
                                self.dynamic_values.insert(*class, previous);
                            }
                            None => {
                                self.dynamic_values.remove(class);
                            }
                        }
                        Some(result)
                    }
                    ("value" | "value:during:", _) => Some(Err(failure("Wrong argument count"))),
                    _ => None,
                };
            }
        }
        let Value::Reference(id) = receiver else {
            return None;
        };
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
        match &self.heap.objects[*id] {
            Object::Closure { .. } if selector == "forkAt:" => answer!(1, {
                self.fork_process(receiver.clone(), Self::integer(&arguments[0])?)
            }),
            Object::Process(process) => {
                let process = *process;
                match selector {
                    "terminate" => answer!(0, {
                        self.terminate_process(process)?;
                        Ok(receiver.clone())
                    }),
                    "isTerminated" => answer!(0, {
                        Ok(Value::Boolean(
                            self.scheduler.state.lock().unwrap().entries[process].status
                                == Status::Finished,
                        ))
                    }),
                    "priority" => answer!(0, {
                        Ok(Value::Integer(
                            self.scheduler.state.lock().unwrap().entries[process].priority,
                        ))
                    }),
                    _ => {}
                }
            }
            Object::Semaphore { .. } => match selector {
                "critical:" => answer!(1, {
                    // No interpreter safe point between acquiring the permit
                    // and installing cleanup: cancellation cannot leak a mutex.
                    self.semaphore_wait(*id, None)?;
                    let result = self.block(arguments[0].clone(), vec![]);
                    self.semaphore_signal(*id)?;
                    result
                }),
                "signal" => answer!(0, { self.semaphore_signal(*id) }),
                "wait" => answer!(0, { self.semaphore_wait(*id, None) }),
                "waitTimeoutMilliseconds:" => answer!(1, {
                    let millis = Self::integer(&arguments[0])?;
                    if !(0..=300_000).contains(&millis) {
                        return Err(failure("Semaphore timeout must be 0..300000 milliseconds"));
                    }
                    self.semaphore_wait(*id, Some(Duration::from_millis(millis as u64)))
                }),
                _ => {}
            },
            Object::Queue { .. } => match selector {
                "next" => answer!(0, { self.queue_next(*id) }),
                "nextPut:" => answer!(1, {
                    let Object::Queue { items, waiters } = &mut self.heap.objects[*id] else {
                        unreachable!()
                    };
                    if items.len() >= 1_000_000 {
                        return Err(failure("Queue size limit exceeded"));
                    }
                    items.push_back(arguments[0].clone());
                    if let Some(next) = waiters.front() {
                        self.scheduler.state.lock().unwrap().wake(*next);
                    }
                    self.reschedule(false)?;
                    Ok(arguments[0].clone())
                }),
                "size" => answer!(0, {
                    let Object::Queue { items, .. } = &self.heap.objects[*id] else {
                        unreachable!()
                    };
                    Ok(Value::Integer(items.len() as i64))
                }),
                "isEmpty" => answer!(0, {
                    let Object::Queue { items, .. } = &self.heap.objects[*id] else {
                        unreachable!()
                    };
                    Ok(Value::Boolean(items.is_empty()))
                }),
                _ => {}
            },
            Object::Instance { class, .. }
                if self.heap.globals.get("ProcessorScheduler") == Some(class) =>
            {
                match selector {
                    "activeProcess" => answer!(0, { Ok(self.process_value.clone()) }),
                    "yield" => answer!(0, {
                        self.reschedule(true)?;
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

impl Drop for Runtime {
    fn drop(&mut self) {
        if !self.root {
            return;
        }
        // Stop native listeners/readers before waiting for their interpreter
        // processes. Arena retention must not keep OS resources open forever.
        for object in &self.heap.objects {
            match object {
                Object::HttpListener(listener) => listener.close(),
                Object::HttpConnection(connection) => connection.close(),
                _ => {}
            }
        }
        let handles = {
            let mut state = self.scheduler.state.lock().unwrap();
            state.shutdown = true;
            state.entries[self.process].status = Status::Finished;
            for id in 1..state.entries.len() {
                state.entries[id].cancel = true;
                state.wake(id);
            }
            state.heap = Some(std::mem::take(&mut self.heap));
            self.scheduler.changed.notify_all();
            std::mem::take(&mut state.handles)
        };
        for handle in handles {
            let _ = handle.join();
        }
    }
}
