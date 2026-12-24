//! `rscode` CLI entrypoint and single-instance desktop launcher.

#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::env;
use std::ffi::OsString;
use std::path::PathBuf;

use cpui_desktop::{Acquired, SingleInstance};
use rscode_workbench::WorkbenchApp;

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
    /// Launch or forward target workspace/file paths to the active instance.
    Launch {
        /// Paths requested on the command line.
        paths: Vec<PathBuf>,
    },
}

/// Parses raw CLI arguments (excluding `argv[0]`).
#[must_use]
pub fn parse_cli_args<I: IntoIterator<Item = OsString>>(args: I) -> CliAction {
    let mut paths = Vec::new();
    for arg in args {
        match arg.to_str() {
            Some("-v" | "--version") => return CliAction::ShowVersion,
            Some("-h" | "--help") => return CliAction::ShowHelp,
            _ => paths.push(PathBuf::from(arg)),
        }
    }
    CliAction::Launch { paths }
}

fn main() -> Result<(), cpui::Error> {
    match parse_cli_args(env::args_os().skip(1)) {
        CliAction::ShowVersion => {
            println!("rscode {APP_VERSION}");
            Ok(())
        }
        CliAction::ShowHelp => {
            println!(
                "rscode {APP_VERSION} — Pure-CPU lightweight code editor\nUsage: rscode [OPTIONS] [PATH...]"
            );
            Ok(())
        }
        CliAction::Launch { paths } => {
            let held_instance = match SingleInstance::acquire(APP_INSTANCE_ID) {
                Ok(Acquired::Held(instance)) => Some(instance),
                Ok(Acquired::Forwarded) => return Ok(()),
                Err(_) => None,
            };
            let app = WorkbenchApp::new_desktop(paths, held_instance);
            let options = WorkbenchApp::window_options_for_size(app.window_size.0, app.window_size.1);
            cpui::run(options, app)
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
            }
        );
    }
}
