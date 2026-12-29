//! Native command glue. Configuration policy executes original Smalltalk.
use crate::{json, runtime::Runtime};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const CONFIGURATION: &str = include_str!("../../src/ServiceTalk-Cluster.st");

pub fn check_file(path: &Path) -> Result<String, String> {
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let mut source = String::new();
    File::open(&path)
        .map_err(|e| e.to_string())?
        .take((json::MAX_BYTES + 1) as u64)
        .read_to_string(&mut source)
        .map_err(|e| e.to_string())?;
    check_document(&source, path.parent().unwrap())
}

/// Return the normalized dependency-ordered services as JSON, without binding
/// ports, creating state directories, acquiring locks or launching processes.
pub fn check_document(source: &str, base_directory: &Path) -> Result<String, String> {
    let mut runtime = Runtime::with_step_limit(10_000_000);
    runtime
        .load_file(CONFIGURATION)
        .map_err(|e| e.to_string())?;
    let class = runtime
        .eval("STClusterConfiguration")
        .map_err(|e| e.to_string())?;
    let document = runtime
        .json_parse_with_float_exponents(source)
        .map_err(|e| e.to_string())?;
    let base = base_directory
        .to_str()
        .ok_or("Non-UTF-8 configuration paths are unsupported")?;
    let base_json =
        json::stringify(&json::Value::String(base.into())).map_err(|e| e.to_string())?;
    let base = runtime.json_parse(&base_json).map_err(|e| e.to_string())?;
    let plan = runtime
        .send_message(&class, "from:baseDirectory:", &[document, base])
        .map_err(|e| e.to_string())?;
    runtime.json_stringify(&plan).map_err(|e| e.to_string())
}
