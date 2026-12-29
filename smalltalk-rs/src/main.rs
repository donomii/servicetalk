use std::{env, fs, process::ExitCode};

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() != 2 || args[0] != "lex" {
        return Err("usage: smalltalk-rs lex FILE (prints byte-start, byte-end, kind)".into());
    }
    let source = fs::read_to_string(&args[1]).map_err(|e| e.to_string())?;
    let tokens = smalltalk_rs::lex(&source).map_err(|e| e.to_string())?;
    for token in tokens {
        println!("{}\t{}\t{:?}", token.span.start, token.span.end, token.kind);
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
