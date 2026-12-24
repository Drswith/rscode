//! CLI entrypoint for the headless `rscode-server` SSH remote daemon.

#![forbid(unsafe_code)]

use std::env;
use std::ffi::OsString;
use std::io::{self, BufReader, BufWriter};
use std::path::PathBuf;
use std::process::ExitCode;

use rscode_server::{SERVER_VERSION, ServerConfig, run_stdio_loop, strip_windows_verbatim_prefix};

/// Parsed CLI command for `rscode-server`.
#[derive(Clone, Debug, PartialEq, Eq)]
enum CliCommand {
    Version,
    Help,
    Serve(ServerConfig),
}

fn parse_args<I: IntoIterator<Item = OsString>>(args: I) -> Result<CliCommand, String> {
    let mut workspace: Option<PathBuf> = None;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let s = arg.to_string_lossy();
        match s.as_ref() {
            "-v" | "--version" => return Ok(CliCommand::Version),
            "-h" | "--help" => return Ok(CliCommand::Help),
            "--stdio" => {}
            "--workspace" => {
                let Some(path) = iter.next() else {
                    return Err("--workspace requires a directory path".to_owned());
                };
                workspace = Some(strip_windows_verbatim_prefix(&PathBuf::from(path)));
            }
            other if other.starts_with("--workspace=") => {
                let path = other.trim_start_matches("--workspace=");
                if path.is_empty() {
                    return Err("--workspace= requires a non-empty path".to_owned());
                }
                workspace = Some(strip_windows_verbatim_prefix(&PathBuf::from(path)));
            }
            unknown => return Err(format!("unknown argument: {unknown}")),
        }
    }

    let workspace = workspace
        .or_else(|| env::current_dir().ok().map(|p| strip_windows_verbatim_prefix(&p)))
        .unwrap_or_else(|| PathBuf::from("."));

    Ok(CliCommand::Serve(ServerConfig { workspace }))
}

fn main() -> ExitCode {
    let cmd = match parse_args(env::args_os().skip(1)) {
        Ok(cmd) => cmd,
        Err(err) => {
            eprintln!("rscode-server error: {err}");
            return ExitCode::FAILURE;
        }
    };

    match cmd {
        CliCommand::Version => {
            println!("rscode-server {SERVER_VERSION}");
            ExitCode::SUCCESS
        }
        CliCommand::Help => {
            println!(
                "rscode-server {SERVER_VERSION} — Headless stdio JSON-RPC remote server\n\
                 Usage: rscode-server [--stdio] [--workspace <PATH>]\n\
                 Options:\n\
                   --stdio             Communicate over Content-Length framed stdin/stdout\n\
                   --workspace <PATH>  Workspace root directory (default: current directory)\n\
                   -v, --version       Print version and exit\n\
                   -h, --help          Print this help and exit"
            );
            ExitCode::SUCCESS
        }
        CliCommand::Serve(config) => {
            let stdin = io::stdin();
            let stdout = io::stdout();
            let mut reader = BufReader::new(stdin.lock());
            let mut writer = BufWriter::new(stdout.lock());
            if let Err(err) = run_stdio_loop(&config, &mut reader, &mut writer) {
                eprintln!("rscode-server session error: {err}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_server_cli_flags() {
        assert_eq!(
            parse_args([OsString::from("--version")]),
            Ok(CliCommand::Version)
        );
        assert_eq!(parse_args([OsString::from("-h")]), Ok(CliCommand::Help));
        assert_eq!(
            parse_args([
                OsString::from("--stdio"),
                OsString::from("--workspace"),
                OsString::from("/tmp/ws"),
            ]),
            Ok(CliCommand::Serve(ServerConfig {
                workspace: PathBuf::from("/tmp/ws"),
            }))
        );
        assert!(parse_args([OsString::from("--bogus")]).is_err());
    }
}
