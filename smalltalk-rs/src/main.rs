use std::{env, fs, process::ExitCode};

const USAGE: &str =
    "usage: smalltalk-rs {lex|parse|parse-method|parse-file|eval|run|run-json|st} FILE [FILE...]";

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() >= 2
        && (args[0] == "eval" || args[0] == "run" || args[0] == "run-json" || args[0] == "st")
    {
        let mut runtime = smalltalk_rs::runtime::Runtime::new();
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

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("smalltalk-rs: {error}");
            ExitCode::FAILURE
        }
    }
}
