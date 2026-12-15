#![forbid(unsafe_code)]
mod command;
mod import;
mod import_legacy;
mod map;
mod route_gpx;
mod routing;
use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(io::stderr().lock(), "mapcraft-cli: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Usage for every subcommand.
fn help() -> String {
    format!(
        "{}\n{}\n{}\n{}\n{}",
        import::USAGE,
        routing::USAGE,
        command::USAGE,
        import_legacy::USAGE,
        map::USAGE
    )
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args_os()
        .skip(1)
        .map(|s| s.into_string().map_err(|_| "arguments must be UTF-8"))
        .collect::<std::result::Result<_, _>>()?;
    match args.as_slice() {
        [cmd, rest @ ..] if cmd == "route" => routing::main(rest),
        [cmd, rest @ ..] if cmd == "command" => command::main(rest),
        [cmd, rest @ ..] if cmd == "import" => import::main(rest),
        [cmd, rest @ ..] if cmd == "import-legacy" => import_legacy::main(rest),
        [cmd, rest @ ..] if cmd == "map" => map::main(rest),
        [flag] if flag == "--help" || flag == "-h" => {
            Ok(writeln!(io::stdout().lock(), "{}", help())?)
        }
        _ => Err(help().into()),
    }
}
