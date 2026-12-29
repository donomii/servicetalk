use smalltalk_rs::runtime::{Runtime, Value};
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
            "rust-files-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
    fn quoted(&self) -> String {
        format!("'{}'", self.0.to_str().unwrap().replace('\'', "''"))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn generic_paths_binary_streams_and_utf8_roundtrip() {
    let dir = Directory::new();
    let mut vm = Runtime::new();
    let value = vm
        .eval(&format!(
            r#"| directory file result |
        directory := {} asFileReference.
        file := directory / '予約.txt'.
        (File named: file fullName) writeStreamDo: [ :out |
            out nextPutAll: '雪😀' utf8Encoded; flush; sync ].
        result := {{ file isFile. file exists. file basename. file extension.
            file basenameWithoutExtension. file contents. directory children size }}.
        file renameTo: 'renamed.txt'.
        result := {{ result. file basename. file contents }}.
        file delete.
        {{ result. file exists. file isFile. directory children size }}"#,
            dir.quoted()
        ))
        .unwrap();
    assert_eq!(
        vm.json_stringify(&value).unwrap(),
        r#"[[[true,true,"予約.txt","txt","予約","雪😀",1],"renamed.txt","雪😀"],false,false,0]"#
    );
}

#[test]
fn write_stream_ensure_closes_on_error_and_nonlocal_return() {
    let dir = Directory::new();
    let mut vm = Runtime::new();
    vm.load_file("Object subclass: #STFileReturn instanceVariableNames: '' classVariableNames: '' package: 'Test'! !STFileReturn methodsFor: 'test'! save: path ^ (File named: path fullName) writeStreamDo: [ :out | out nextPutAll: 'returned' utf8Encoded. ^ 7 ] ! !").unwrap();
    assert_eq!(
        vm.eval(&format!(
            "STFileReturn new save: ({} asFileReference / 'return')",
            dir.quoted()
        ))
        .unwrap(),
        Value::Integer(7)
    );
    assert_eq!(
        fs::read_to_string(dir.0.join("return")).unwrap(),
        "returned"
    );
    let stream = vm.eval(&format!("| stream | [ (File named: ({} asFileReference / 'error') fullName) writeStreamDo: [ :out | stream := out. out nextPutAll: 'partial' utf8Encoded. self error: 'test' ] ] on: Error do: [ :error | nil ]. stream", dir.quoted())).unwrap();
    assert!(vm
        .send_message(&stream, "sync", &[])
        .unwrap_err()
        .0
        .contains("closed"));
    vm.send_message(&stream, "close", &[]).unwrap();
    assert!(vm.send_message(&stream, "copy", &[]).is_err());
    assert_eq!(fs::read_to_string(dir.0.join("error")).unwrap(), "partial");
}

#[test]
fn invalid_files_destinations_and_binary_data_signal_catchable_errors() {
    let dir = Directory::new();
    fs::write(dir.0.join("a"), "original").unwrap();
    fs::write(dir.0.join("b"), "preserved").unwrap();
    fs::write(dir.0.join("bad"), [0xff]).unwrap();
    let mut vm = Runtime::new();
    for source in [
        "(directory / 'missing') contents",
        "directory contents",
        "(directory / 'bad') contents",
        "(directory / 'a') renameTo: 'b'",
        "(directory / 'a') renameTo: '../outside'",
        "(File named: directory fullName) writeStreamDo: [ :out | nil ]",
        "(File named: (directory / 'wrong') fullName) writeStreamDo: [ :out | out nextPutAll: 'text' ]",
    ] {
        let value = vm.eval(&format!("| directory | directory := {} asFileReference. [ {source}. false ] on: Error do: [ :error | true ]", dir.quoted())).unwrap();
        assert_eq!(value, Value::Boolean(true), "{source}");
    }
    assert_eq!(fs::read_to_string(dir.0.join("a")).unwrap(), "original");
    assert_eq!(fs::read_to_string(dir.0.join("b")).unwrap(), "preserved");
}

#[test]
fn contents_are_bounded_before_decoding() {
    let dir = Directory::new();
    fs::write(dir.0.join("large"), vec![b'a'; 4 * 1024 * 1024 + 1]).unwrap();
    let mut vm = Runtime::new();
    let error = vm
        .eval(&format!(
            "({} asFileReference / 'large') contents",
            dir.quoted()
        ))
        .unwrap_err();
    assert!(error.0.contains("4 MiB"), "{error}");
}

#[test]
fn ordered_collection_keeps_order_and_array_conversion_is_a_copy() {
    let mut vm = Runtime::new();
    let value = vm.eval("| items array result | items := OrderedCollection new. items add: 3; add: 1; add: nil. array := items asArray. array at: 1 put: 99. result := OrderedCollection new. items do: [ :each | result add: each ]. { items size. result asArray. array }").unwrap();
    assert_eq!(
        vm.json_stringify(&value).unwrap(),
        r#"[3,[3,1,null],[99,1,null]]"#
    );
}

#[test]
fn terminating_writer_runs_stream_cleanup_in_its_smalltalk_ensure() {
    let dir = Directory::new();
    let mut vm = Runtime::new();
    let value = vm.eval(&format!("| stream ready gate worker | ready := Semaphore new. gate := Semaphore new. worker := [ (File named: ({} asFileReference / 'terminated') fullName) writeStreamDo: [ :out | stream := out. out nextPutAll: 'written' utf8Encoded; sync. ready signal. gate wait ] ] fork. ready wait. worker terminate. [ stream sync. false ] on: Error do: [ :error | true ]", dir.quoted())).unwrap();
    assert_eq!(value, Value::Boolean(true));
    assert_eq!(
        fs::read_to_string(dir.0.join("terminated")).unwrap(),
        "written"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn retained_closed_stream_objects_do_not_retain_descriptors() {
    let dir = Directory::new();
    let path = dir.0.join("output");
    let mut vm = Runtime::new();
    vm.eval(&format!("1 to: 150 do: [ :index | (File named: ({} asFileReference / 'output') fullName) writeStreamDo: [ :out | out nextPutAll: 'x' utf8Encoded; sync ] ]", dir.quoted())).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "x");
    assert!(!fs::read_dir("/proc/self/fd").unwrap().any(|entry| {
        entry
            .ok()
            .and_then(|e| fs::read_link(e.path()).ok())
            .is_some_and(|p| p == path)
    }));
}

#[test]
fn stdio_writes_explicit_utf8_and_arbitrary_byte_arrays_without_text_conversion() {
    let dir = Directory::new();
    let file = dir.0.join("stdio.st");
    fs::write(
        &file,
        "Stdio stdout nextPutAll: '雪😀' utf8Encoded; lf. Stdio stderr nextPutAll: #[0 255].",
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_smalltalk-rs"))
        .arg("st")
        .arg(file)
        .env_clear()
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(output.stdout, "雪😀\n".as_bytes());
    assert_eq!(output.stderr, [0, 255]);
}
