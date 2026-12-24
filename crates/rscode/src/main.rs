//! `rscode` CLI entrypoint and single-instance desktop launcher.

#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::env;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use cpui_desktop::{Acquired, SingleInstance};
use rscode_workbench::{RemoteSshTarget, WorkbenchApp, parse_remote_ssh_uri};

const APP_INSTANCE_ID: &str = "io.github.drswith.rscode";
const APP_VERSION: &str = match option_env!("RSCODE_VERSION") {
    Some(ver) => ver,
    None => env!("CARGO_PKG_VERSION"),
};

/// Parsed command-line action for `rscode`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliAction {
    /// Print version and exit.
    ShowVersion,
    /// Print usage help and exit.
    ShowHelp,
    /// Launch or forward target workspace/file paths (or remote SSH target) to the active instance.
    Launch {
        /// Paths requested on the command line.
        paths: Vec<PathBuf>,
        /// Optional parsed `--remote ssh://[user@]host[:port]/path` destination.
        remote: Option<RemoteSshTarget>,
    },
    /// Invalid CLI flag or malformed `--remote` URI.
    Error(String),
}

/// Parses raw CLI arguments (excluding `argv[0]`).
#[must_use]
pub fn parse_cli_args<I: IntoIterator<Item = OsString>>(args: I) -> CliAction {
    let mut paths = Vec::new();
    let mut remote: Option<RemoteSshTarget> = None;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.to_str() {
            Some("-v" | "--version") => return CliAction::ShowVersion,
            Some("-h" | "--help") => return CliAction::ShowHelp,
            Some("--remote") => {
                let Some(uri_os) = iter.next() else {
                    return CliAction::Error("--remote requires an ssh:// URI".to_owned());
                };
                let Some(uri) = uri_os.to_str() else {
                    return CliAction::Error("--remote URI must be valid UTF-8".to_owned());
                };
                match parse_remote_ssh_uri(uri) {
                    Ok(target) => remote = Some(target),
                    Err(err) => return CliAction::Error(err),
                }
            }
            Some(flag) if flag.starts_with("--remote=") => {
                let uri = flag.trim_start_matches("--remote=");
                match parse_remote_ssh_uri(uri) {
                    Ok(target) => remote = Some(target),
                    Err(err) => return CliAction::Error(err),
                }
            }
            _ => paths.push(PathBuf::from(arg)),
        }
    }
    CliAction::Launch { paths, remote }
}

fn main() -> ExitCode {
    match parse_cli_args(env::args_os().skip(1)) {
        CliAction::ShowVersion => {
            println!("rscode {APP_VERSION}");
            ExitCode::SUCCESS
        }
        CliAction::ShowHelp => {
            println!(
                "rscode {APP_VERSION} — Pure-CPU lightweight code editor\n\
                 Usage: rscode [OPTIONS] [PATH...]\n\
                 Options:\n\
                   --remote ssh://host/path  Connect to a remote workspace via rscode-server\n\
                   -v, --version             Print version and exit\n\
                   -h, --help                Print this help and exit"
            );
            ExitCode::SUCCESS
        }
        CliAction::Error(err) => {
            eprintln!("rscode error: {err}");
            ExitCode::FAILURE
        }
        CliAction::Launch { paths, remote } => {
            let held_instance = if remote.is_none() {
                match SingleInstance::acquire(APP_INSTANCE_ID) {
                    Ok(Acquired::Held(instance)) => Some(instance),
                    Ok(Acquired::Forwarded) => return ExitCode::SUCCESS,
                    Err(_) => None,
                }
            } else {
                None
            };
            let mut app = WorkbenchApp::new_desktop(paths, held_instance);
            if let Some(target) = remote {
                app.connect_remote(rscode_workbench::RemoteTransport::Ssh(target));
            }
            let options = WorkbenchApp::window_options_for_size(app.window_size.0, app.window_size.1);
            match cpui::run(options, app) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("rscode runtime error: {err}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_version_help_and_workspace_paths() {
        assert_eq!(
            parse_cli_args([OsString::from("--version")]),
            CliAction::ShowVersion
        );
        assert_eq!(
            parse_cli_args([OsString::from("-h")]),
            CliAction::ShowHelp
        );
        assert_eq!(
            parse_cli_args([OsString::from("."), OsString::from("src/main.rs")]),
            CliAction::Launch {
                paths: vec![PathBuf::from("."), PathBuf::from("src/main.rs")],
                remote: None,
            }
        );
    }

    #[test]
    fn parses_remote_ssh_uris_and_rejects_invalid_ones() {
        assert_eq!(
            parse_cli_args([
                OsString::from("--remote"),
                OsString::from("ssh://dev@example.com:2222/workspace/app"),
            ]),
            CliAction::Launch {
                paths: Vec::new(),
                remote: Some(RemoteSshTarget {
                    user: Some("dev".to_owned()),
                    host: "example.com".to_owned(),
                    port: Some(2222),
                    workspace_path: "/workspace/app".to_owned(),
                }),
            }
        );
        assert_eq!(
            parse_cli_args([OsString::from("--remote=ssh://box/srv/repo")]),
            CliAction::Launch {
                paths: Vec::new(),
                remote: Some(RemoteSshTarget {
                    user: None,
                    host: "box".to_owned(),
                    port: None,
                    workspace_path: "/srv/repo".to_owned(),
                }),
            }
        );
        assert!(matches!(
            parse_cli_args([OsString::from("--remote"), OsString::from("http://bad/path")]),
            CliAction::Error(_)
        ));
        assert!(matches!(
            parse_cli_args([OsString::from("--remote")]),
            CliAction::Error(_)
        ));
        assert!(matches!(
            parse_cli_args([OsString::from("--remote=ssh://host:99999/ws")]),
            CliAction::Error(_)
        ));
    }
}
