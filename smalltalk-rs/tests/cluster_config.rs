use smalltalk_rs::{cluster_config::check_document, json, paths};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.run");
        fs::create_dir_all(&root).unwrap();
        let path = root.join(format!(
            "rust-config-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn dependency_batches_keep_input_order_and_allow_transitive_facades() {
    let source = r#"{"services":[
        {"name":"front","role":"facade","port":18004,"peer":"middle"},
        {"name":"middle","role":"facade","port":18003,"peer":"base"},
        {"name":"other","role":"counter","port":18002},
        {"name":"base","role":"counter","port":18001}] }"#;
    let output = check_document(source, std::path::Path::new(".")).unwrap();
    let json::Value::Array(values) = json::parse(&output).unwrap() else {
        panic!()
    };
    let names: Vec<_> = values
        .iter()
        .map(|value| {
            let json::Value::Object(fields) = value else {
                panic!()
            };
            fields.iter().find(|(k, _)| k == "name").unwrap().1.clone()
        })
        .collect();
    assert_eq!(
        names,
        ["other", "base", "middle", "front"].map(|name| json::Value::String(name.into()))
    );
}

#[test]
fn ports_retain_json_integer_token_semantics_without_changing_service_json() {
    for port in [
        "true",
        "18000.0",
        "18e3",
        "180000e-1",
        "1023",
        "65536",
        "null",
    ] {
        assert!(
            check_document(
                &format!(r#"{{"services":[{{"name":"a","role":"counter","port":{port}}}]}}"#),
                std::path::Path::new(".")
            )
            .is_err(),
            "{port}"
        );
    }
    assert_eq!(json::parse("18e3").unwrap(), json::Value::Integer(18000));
    assert_eq!(
        json::parse_with_float_exponents("18e3").unwrap(),
        json::Value::Float(18000.0)
    );
    assert_eq!(
        json::parse_with_float_exponents("-0").unwrap(),
        json::Value::Integer(0)
    );
    assert!(json::parse_with_float_exponents("1e999").is_err());
}

#[test]
fn malformed_fields_peer_cycles_and_names_are_rejected() {
    for source in [
        r#"{"services":[]}"#,
        r#"{"services":[{"name":"A","role":"counter","port":18000}]}"#,
        r#"{"services":[{"name":"a","role":"counter","port":18000,"extra":true}]}"#,
        r#"{"services":[{"name":"a","role":"facade","port":18000,"peer":"a"}]}"#,
        r#"{"services":[{"name":"a","role":"facade","port":18000,"peer":[]}]}"#,
    ] {
        assert!(
            check_document(source, std::path::Path::new(".")).is_err(),
            "{source}"
        );
    }
}

#[test]
fn checking_persistence_paths_creates_no_state_and_does_not_strip_nonblank_names() {
    let directory = Directory::new();
    let output = check_document(r#"{"services":[{"name":"stock","role":"inventory","port":18000,"data_dir":" ../not-created/../ state "}]}"#, &directory.0).unwrap();
    assert!(output.contains(" state "));
    assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 0);
    for blank in ["", " ", "\t\r\n", "\u{1c}", "\u{a0}", "\u{2003}"] {
        let quoted = json::stringify(&json::Value::String(blank.into())).unwrap();
        assert!(check_document(&format!(r#"{{"services":[{{"name":"a","role":"inventory","port":18000,"data_dir":{quoted}}}]}}"#), &directory.0).is_err());
    }
}

#[test]
fn path_resolution_normalizes_missing_components_and_preserves_the_root() {
    let directory = Directory::new();
    assert_eq!(
        paths::resolve(&directory.0.join("missing/../child/./state")).unwrap(),
        directory.0.join("child/state")
    );
    assert_eq!(
        paths::resolve(std::path::Path::new("/../../")).unwrap(),
        PathBuf::from("/")
    );
    assert!(!directory.0.join("child").exists());
}

#[cfg(unix)]
#[test]
fn symlinks_are_resolved_before_parent_segments_including_missing_targets() {
    use std::os::unix::fs::symlink;
    let directory = Directory::new();
    fs::create_dir_all(directory.0.join("real/nested")).unwrap();
    symlink("real/nested", directory.0.join("link")).unwrap();
    symlink("missing/nested", directory.0.join("dangling")).unwrap();
    symlink(
        directory.0.join("real/nested"),
        directory.0.join("absolute"),
    )
    .unwrap();
    for link in ["link", "absolute"] {
        assert_eq!(
            paths::resolve(&directory.0.join(format!("{link}/../state"))).unwrap(),
            directory.0.join("real/state")
        );
    }
    assert_eq!(
        paths::resolve(&directory.0.join("dangling/../state")).unwrap(),
        directory.0.join("missing/state")
    );
    symlink("loop", directory.0.join("loop")).unwrap();
    assert!(paths::resolve(&directory.0.join("loop/state"))
        .unwrap_err()
        .to_string()
        .contains("symlink limit"));
}
