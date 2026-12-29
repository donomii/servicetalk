use std::{env, fs, process::ExitCode};

const USAGE: &str =
    "usage: smalltalk-rs {lex|parse|parse-method|parse-file|eval|run|run-json|st|check-config|cluster|serve|client|shop-client|demo} FILE [FILE...]";

// The service CLI owns this handle until interpreter shutdown, including when
// launched directly without Python. Journal contents/policy remain Smalltalk.
fn service_state_lock() -> Result<Option<fs::File>, String> {
    let Some(directory) = env::var_os("ST_DATA_DIR") else {
        return Ok(None);
    };
    let role = env::var("ST_ROLE").unwrap_or_default();
    if !matches!(role.as_str(), "inventory" | "orders") || directory.is_empty() {
        return Err("ST_DATA_DIR requires inventory or orders and a nonempty path".into());
    }
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let path = fs::canonicalize(directory).map_err(|e| e.to_string())?;
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(path.join(".lock"))
        .map_err(|e| e.to_string())?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Err(format!(
            "{role} state directory is already in use: {}",
            path.display()
        )),
        Err(fs::TryLockError::Error(error)) => Err(error.to_string()),
    }
}

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if !args.is_empty()
        && args[0] == "demo"
        && (args.len() == 1 || (args.len() == 2 && args[1] == "--shop"))
    {
        return smalltalk_rs::cluster::demo(args.len() == 2);
    }
    if args.len() == 2 && args[0] == "cluster" {
        return smalltalk_rs::cluster::run_file(std::path::Path::new(&args[1]));
    }
    if args.len() == 1 && args[0] == "serve" {
        let _state_lock = service_state_lock()?;
        return embedded(include_str!("../../scripts/serve.st"));
    }
    if (args.len() == 1 || args.len() == 2) && (args[0] == "client" || args[0] == "shop-client") {
        let url = args
            .get(1)
            .map(|s| s.to_str().ok_or("URL must be UTF-8"))
            .transpose()?;
        return smalltalk_rs::cluster::run_client(args[0] == "shop-client", url);
    }
    if args.len() == 2 && args[0] == "check-config" {
        println!(
            "{}",
            smalltalk_rs::cluster_config::check_file(std::path::Path::new(&args[1]))?
        );
        return Ok(());
    }
    if args.len() >= 2
        && (args[0] == "eval" || args[0] == "run" || args[0] == "run-json" || args[0] == "st")
    {
        let _state_lock = if args[0] == "st" {
            service_state_lock()?
        } else {
            None
        };
        // File-ins used as long-lived programs include journal replay before
        // the server can accept a fresh turn. Keep this bounded, but separate
        // it from the smaller expression/inspection budget (100,000 steps).
        let mut runtime = if args[0] == "st" {
            smalltalk_rs::runtime::Runtime::with_step_limit(10_000_000)
        } else {
            smalltalk_rs::runtime::Runtime::new()
        };
        let mut result = smalltalk_rs::runtime::Value::Nil;
        if args[0] == "eval" && args.len() != 2 {
            return Err("usage: smalltalk-rs eval FILE".into());
        }
        for path in &args[1..] {
            let source = fs::read_to_string(path).map_err(|e| e.to_string())?;
            result = if args[0] == "eval" {
                runtime.eval(&source)
            } else {
                runtime.load_file(&source)
            }
            .map_err(|e| e.to_string())?;
        }
        if args[0] == "st" {
            return Ok(());
        }
        let output = if args[0] == "run-json" {
            runtime.json_stringify(&result)
        } else {
            runtime.value_json(&result)
        }
        .map_err(|e| e.to_string())?;
        println!("{output}");
        return Ok(());
    }
    if args.len() != 2 {
        return Err(USAGE.into());
    }
    let source = fs::read_to_string(&args[1]).map_err(|e| e.to_string())?;
    match args[0].to_str() {
        Some("lex") => {
            let tokens = smalltalk_rs::lex(&source).map_err(|e| e.to_string())?;
            for token in tokens {
                println!("{}\t{}\t{:?}", token.span.start, token.span.end, token.kind);
            }
        }
        Some("parse") => println!(
            "{}",
            smalltalk_rs::parser::parse_script(&source)
                .map_err(|e| e.to_string())?
                .to_json()
        ),
        Some("parse-method") => println!(
            "{}",
            smalltalk_rs::parser::parse_method(&source)
                .map_err(|e| e.to_string())?
                .to_json()
        ),
        Some("parse-file") => println!(
            "{}",
            smalltalk_rs::syntax_json::file_json(
                &smalltalk_rs::parser::parse_file(&source).map_err(|e| e.to_string())?
            )
        ),
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn embedded(script: &str) -> Result<(), String> {
    let mut runtime = smalltalk_rs::runtime::Runtime::with_step_limit(10_000_000);
    runtime
        .load_file(include_str!("../../src/ServiceTalk.st"))
        .map_err(|e| e.to_string())?;
    runtime.load_file(script).map_err(|e| e.to_string())?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("smalltalk-rs: {error}");
            ExitCode::FAILURE
        }
    }
}
