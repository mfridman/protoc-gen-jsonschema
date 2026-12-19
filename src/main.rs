use std::process::ExitCode;

use protoc_gen_jsonschema::{plugin, schema};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--version" {
        println!("protoc-gen-jsonschema {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprintln!("usage: protoc-gen-jsonschema [--version]");
        return ExitCode::FAILURE;
    }
    match plugin::run(
        std::io::stdin().lock(),
        std::io::stdout().lock(),
        schema::generate,
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("protoc-gen-jsonschema: {error}");
            ExitCode::FAILURE
        }
    }
}
