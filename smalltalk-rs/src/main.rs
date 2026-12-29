use std::{env, fs, process::ExitCode};

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err("usage: smalltalk-rs {lex|parse|parse-method|parse-file} FILE".into());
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
        _ => return Err("usage: smalltalk-rs {lex|parse|parse-method|parse-file} FILE".into()),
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
