use std::process::Command;

#[test]
fn help_is_available_without_runtime_configuration_and_usage_errors_still_fail() {
    let invoke = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_smalltalk-rs"))
            .args(arguments)
            .env_clear()
            .env("PATH", "/nonexistent")
            .env("ST_ROLE", "invalid-role")
            .env("ST_DATA_DIR", "")
            .output()
            .unwrap()
    };
    let help = invoke(&["--help"]);
    assert!(help.status.success(), "{:?}", help.stderr);
    assert!(help.stderr.is_empty());
    let text = std::str::from_utf8(&help.stdout).unwrap();
    for command in ["demo [--shop]", "cluster CONFIG", "run-json FILE..."] {
        assert!(text.contains(command), "missing {command}");
    }
    let short = invoke(&["-h"]);
    assert!(short.status.success());
    assert!(short.stderr.is_empty());
    assert_eq!(short.stdout, help.stdout);
    for arguments in [
        &[][..],
        &["--unknown"][..],
        &["--help", "--extra"][..],
        &["typo", "/nonexistent/smalltalk-rs-input.st"][..],
    ] {
        let output = invoke(arguments);
        assert!(!output.status.success(), "{arguments:?}");
        assert!(output.stdout.is_empty());
        let error = std::str::from_utf8(&output.stderr).unwrap();
        assert!(
            error.contains("usage: smalltalk-rs"),
            "{arguments:?}: {error}"
        );
        assert!(error.contains("--help"), "{arguments:?}: {error}");
    }
    let missing = invoke(&["lex", "/nonexistent/smalltalk-rs-input.st"]);
    assert!(!missing.status.success());
    assert!(missing.stdout.is_empty());
    assert!(!missing.stderr.is_empty());
    assert!(!std::str::from_utf8(&missing.stderr)
        .unwrap()
        .contains("usage: smalltalk-rs"));
}
