//! Original native process supervision; configuration/readiness policy is Smalltalk.
use crate::{
    cluster_config, json,
    platform::Signals,
    runtime::{Runtime, Value},
};
use std::collections::HashMap;
use std::io::{self, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, Instant};

struct Service {
    name: String,
    role: String,
    port: u16,
    peer: Option<String>,
    data: Option<String>,
}
fn services(plan: &str) -> Result<Vec<Service>, String> {
    let json::Value::Array(array) = json::parse(plan).map_err(|e| e.to_string())? else {
        return Err("Invalid configuration plan".into());
    };
    array
        .into_iter()
        .map(|value| {
            let json::Value::Object(fields) = value else {
                return Err("Invalid service plan".into());
            };
            let fields: HashMap<_, _> = fields.into_iter().collect();
            let string = |key: &str| match fields.get(key) {
                Some(json::Value::String(value)) => Ok(value.clone()),
                _ => Err(format!("Invalid plan field: {key}")),
            };
            let Some(json::Value::Integer(port)) = fields.get("port") else {
                return Err("Invalid plan port".into());
            };
            Ok(Service {
                name: string("name")?,
                role: string("role")?,
                port: u16::try_from(*port).map_err(|e| e.to_string())?,
                peer: fields
                    .contains_key("peer")
                    .then(|| string("peer"))
                    .transpose()?,
                data: fields
                    .contains_key("data_dir")
                    .then(|| string("data_dir"))
                    .transpose()?,
            })
        })
        .collect()
}
struct OwnedChild {
    name: String,
    child: Child,
}
impl OwnedChild {
    fn stop(&mut self) {
        // A successful try_wait reaps the leader: never signal that PID again.
        match self.child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => {}
            Err(_) => {
                let _ = self.child.kill();
                let _ = self.child.wait();
                return;
            }
        }
        let _ = crate::platform::signal_group(self.child.id(), 15);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => {}
                Err(_) => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    return;
                }
            }
            if Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = crate::platform::signal_group(self.child.id(), 9);
        let _ = self.child.wait();
    }
}
struct Children(Vec<OwnedChild>);
impl Children {
    fn check(&mut self) -> Result<(), String> {
        for child in &mut self.0 {
            if let Some(status) = child.child.try_wait().map_err(|e| e.to_string())? {
                return Err(format!(
                    "{} exited with status {status}; stopping cluster",
                    child.name
                ));
            }
        }
        Ok(())
    }
}
impl Drop for Children {
    fn drop(&mut self) {
        for child in self.0.iter_mut().rev() {
            child.stop();
        }
    }
}

fn announce(text: &str) -> Result<(), String> {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{text}")
        .and_then(|_| stdout.flush())
        .map_err(|e| e.to_string())
}
struct Probe {
    runtime: Runtime,
    class: Value,
}
impl Probe {
    fn new() -> Result<Self, String> {
        let mut runtime = Runtime::new();
        runtime
            .load_file(include_str!("../../src/ServiceTalk-Cluster.st"))
            .map_err(|e| e.to_string())?;
        let class = runtime
            .eval("STClusterConfiguration")
            .map_err(|e| e.to_string())?;
        Ok(Self { runtime, class })
    }
    fn healthy(&mut self, url: &str) -> Result<bool, String> {
        let quoted =
            json::stringify(&json::Value::String(url.into())).map_err(|e| e.to_string())?;
        let url = self
            .runtime
            .json_parse(&quoted)
            .map_err(|e| e.to_string())?;
        let value = self
            .runtime
            .send_message(&self.class, "isHealthy:", &[url])
            .map_err(|e| e.to_string())?;
        Ok(value == Value::Boolean(true))
    }
}

struct LaunchHooks<'a> {
    stopping: &'a dyn Fn() -> bool,
    spawn: &'a mut dyn FnMut(&mut Command) -> io::Result<Child>,
    healthy: &'a mut dyn FnMut(&str) -> Result<bool, String>,
    timeout: Duration,
}

fn launch(plan: Vec<Service>, signals: &Signals) -> Result<Children, String> {
    let mut probe = Probe::new()?;
    launch_with(
        plan,
        LaunchHooks {
            stopping: &|| signals.stopping(),
            spawn: &mut |command| command.spawn(),
            healthy: &mut |url| probe.healthy(url),
            timeout: Duration::from_secs(20),
        },
    )
}

fn launch_with(plan: Vec<Service>, hooks: LaunchHooks<'_>) -> Result<Children, String> {
    let mut children = Children(Vec::new());
    let mut reservations = HashMap::new();
    let urls: HashMap<_, _> = plan
        .iter()
        .map(|s| (s.name.clone(), format!("http://127.0.0.1:{}", s.port)))
        .collect();
    // Reserve every port before launching or creating any persistent state.
    for service in &plan {
        let listener = TcpListener::bind(("127.0.0.1", service.port))
            .map_err(|e| format!("{}: cannot bind {}: {e}", service.name, urls[&service.name]))?;
        reservations.insert(service.name.clone(), listener);
    }
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    for service in &plan {
        if (hooks.stopping)() {
            return Ok(children);
        }
        children.check()?;
        reservations.remove(&service.name);
        let mut command = Command::new(&executable);
        command
            .arg("serve")
            .env("ST_NAME", &service.name)
            .env("ST_ROLE", &service.role)
            .env("ST_PORT", service.port.to_string())
            .env_remove("ST_DATA_DIR")
            .env_remove("ST_PEER");
        if let Some(peer) = &service.peer {
            command.env("ST_PEER", &urls[peer]);
        }
        if let Some(data) = &service.data {
            command.env("ST_DATA_DIR", data);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let child = (hooks.spawn)(&mut command)
            .map_err(|e| format!("{}: could not launch service: {e}", service.name))?;
        let pid = child.id();
        children.0.push(OwnedChild {
            name: service.name.clone(),
            child,
        });
        let deadline = Instant::now() + hooks.timeout;
        loop {
            if (hooks.stopping)() {
                return Ok(children);
            }
            children.check()?;
            if (hooks.healthy)(&urls[&service.name])? {
                break;
            }
            if Instant::now() >= deadline {
                return Err(format!("{}: not healthy within 20 seconds", service.name));
            }
            thread::sleep(Duration::from_millis(50));
        }
        announce(&format!(
            "ready {} {} pid={pid}",
            service.name, urls[&service.name]
        ))?;
    }
    Ok(children)
}

pub fn run_file(path: &Path) -> Result<(), String> {
    let signals = Signals::install().map_err(|e| e.to_string())?;
    let plan = services(&cluster_config::check_file(path)?)?;
    let mut children = launch(plan, &signals)?;
    if signals.stopping() {
        return Ok(());
    }
    announce("Cluster ready. Press Ctrl-C to stop.")?;
    while !signals.stopping() {
        children.check()?;
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// Execute the original client script with an image-local URL override.
pub fn run_client(shop: bool, url: Option<&str>) -> Result<(), String> {
    let mut runtime = Runtime::with_step_limit(10_000_000);
    if let Some(url) = url {
        runtime.set_environment_variable("ST_URL", url);
    }
    runtime
        .load_file(include_str!("../../src/ServiceTalk.st"))
        .map_err(|e| e.to_string())?;
    runtime
        .load_file(if shop {
            include_str!("../../scripts/shop-client.st")
        } else {
            include_str!("../../scripts/client.st")
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Select free ports in the existing example metadata, supervise its services,
/// and execute the unchanged Smalltalk demo client. No Rust business workflow.
pub fn demo(shop: bool) -> Result<(), String> {
    let signals = Signals::install().map_err(|e| e.to_string())?;
    let mut document = json::parse(if shop {
        include_str!("../../examples/shop.json")
    } else {
        include_str!("../../cluster.json")
    })
    .map_err(|e| e.to_string())?;
    let json::Value::Object(fields) = &mut document else {
        return Err("Invalid example".into());
    };
    let Some((_, json::Value::Array(services))) =
        fields.iter_mut().find(|(key, _)| key == "services")
    else {
        return Err("Invalid example services".into());
    };
    let mut ports = Vec::new();
    for service in services {
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let json::Value::Object(fields) = service else {
            return Err("Invalid example service".into());
        };
        let (_, value) = fields
            .iter_mut()
            .find(|(key, _)| key == "port")
            .ok_or("Missing example port")?;
        *value = json::Value::Integer(port.into());
        ports.push(listener);
    }
    let source = json::stringify(&document).map_err(|e| e.to_string())?;
    let plan = services_from_example(&source)?;
    let frontend = plan.last().ok_or("Empty example")?.port;
    drop(ports);
    let mut children = launch(plan, &signals)?;
    if signals.stopping() {
        return Ok(());
    }
    children.check()?;
    let result = run_client(shop, Some(&format!("http://127.0.0.1:{frontend}")));
    if signals.stopping() {
        return Ok(());
    }
    result?;
    children.check()
}
fn services_from_example(source: &str) -> Result<Vec<Service>, String> {
    services(&cluster_config::check_document(source, Path::new("."))?)
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::process::Stdio;

    #[test]
    fn child_helper() {
        if std::env::var_os("ST_NATIVE_TEST_CHILD").is_some() {
            loop {
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
    fn fixture_plan() -> Vec<Service> {
        let listeners: Vec<_> = (0..2)
            .map(|_| TcpListener::bind(("127.0.0.1", 0)).unwrap())
            .collect();
        listeners
            .iter()
            .enumerate()
            .map(|(index, listener)| Service {
                name: format!("service-{index}"),
                role: "counter".into(),
                port: listener.local_addr().unwrap().port(),
                peer: None,
                data: None,
            })
            .collect()
    }
    fn helper() -> io::Result<Child> {
        use std::os::unix::process::CommandExt;
        Command::new(std::env::current_exe()?)
            .args(["--exact", "cluster::tests::child_helper"])
            .env("ST_NATIVE_TEST_CHILD", "1")
            .process_group(0)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    }
    #[test]
    fn later_launch_failure_reaps_the_started_child() {
        let ids = RefCell::new(Vec::new());
        let result = launch_with(
            fixture_plan(),
            LaunchHooks {
                stopping: &|| false,
                spawn: &mut |_| {
                    if !ids.borrow().is_empty() {
                        return Err(io::Error::other("simulated spawn failure"));
                    }
                    let child = helper()?;
                    ids.borrow_mut().push(child.id());
                    Ok(child)
                },
                healthy: &mut |_| Ok(true),
                timeout: Duration::from_millis(10),
            },
        );
        assert!(matches!(result, Err(error) if error.contains("could not launch service")));
        assert_eq!(ids.borrow().len(), 1);
        assert!(!Path::new(&format!("/proc/{}", ids.borrow()[0])).exists());
    }
    #[test]
    fn readiness_timeout_reaps_the_started_child() {
        let id = Cell::new(0);
        let result = launch_with(
            fixture_plan(),
            LaunchHooks {
                stopping: &|| false,
                spawn: &mut |_| {
                    let child = helper()?;
                    id.set(child.id());
                    Ok(child)
                },
                healthy: &mut |_| Ok(false),
                timeout: Duration::from_millis(10),
            },
        );
        assert!(matches!(result, Err(error) if error.contains("not healthy")));
        assert!(!Path::new(&format!("/proc/{}", id.get())).exists());
    }
    #[test]
    fn stop_requested_during_startup_returns_owned_children_for_cleanup() {
        let stopping = Cell::new(false);
        let id = Cell::new(0);
        let children = launch_with(
            fixture_plan(),
            LaunchHooks {
                stopping: &|| stopping.get(),
                spawn: &mut |_| {
                    let child = helper()?;
                    id.set(child.id());
                    stopping.set(true);
                    Ok(child)
                },
                healthy: &mut |_| panic!("stopped startup must not probe"),
                timeout: Duration::from_millis(10),
            },
        )
        .unwrap();
        assert_eq!(children.0.len(), 1);
        drop(children);
        assert!(!Path::new(&format!("/proc/{}", id.get())).exists());
    }
}
