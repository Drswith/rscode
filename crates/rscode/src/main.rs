//! `rscode` CLI entrypoint and single-instance desktop launcher.

#![deny(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod macos_menu;

use std::env;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use cpui::{App, AppControl, Frame, Rect, Ui, Window};
use cpui_desktop::{Acquired, SingleInstance};
use macos_menu::MacosMenuBridge;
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
        /// Paths requested on the command line (including `.code-workspace` files).
        paths: Vec<PathBuf>,
        /// Folders explicitly passed via `--add <dir>` to append to the active workspace.
        add_folders: Vec<PathBuf>,
        /// Optional parsed `--remote ssh://[user@]host[:port]/path` destination.
        remote: Option<RemoteSshTarget>,
        /// Optional explicit display locale override (`--locale <tag>`).
        locale: Option<String>,
    },
    /// Invalid CLI flag or malformed `--remote` URI.
    Error(String),
}

/// Parses raw CLI arguments (excluding `argv[0]`).
#[must_use]
pub fn parse_cli_args<I: IntoIterator<Item = OsString>>(args: I) -> CliAction {
    let mut paths = Vec::new();
    let mut add_folders = Vec::new();
    let mut remote: Option<RemoteSshTarget> = None;
    let mut locale: Option<String> = None;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.to_str() {
            Some("-v" | "--version") => return CliAction::ShowVersion,
            Some("-h" | "--help") => return CliAction::ShowHelp,
            Some("--locale") => {
                let Some(tag_os) = iter.next() else {
                    return CliAction::Error("--locale requires a language tag".to_owned());
                };
                let Some(tag) = tag_os.to_str() else {
                    return CliAction::Error("--locale tag must be valid UTF-8".to_owned());
                };
                if tag.trim().is_empty() {
                    return CliAction::Error("--locale requires a non-empty language tag".to_owned());
                }
                locale = Some(tag.trim().to_owned());
            }
            Some(flag) if flag.starts_with("--locale=") => {
                let tag = flag.trim_start_matches("--locale=").trim();
                if tag.is_empty() {
                    return CliAction::Error("--locale requires a non-empty language tag".to_owned());
                }
                locale = Some(tag.to_owned());
            }
            Some("--add") => {
                let Some(dir_os) = iter.next() else {
                    return CliAction::Error("--add requires a folder path".to_owned());
                };
                add_folders.push(PathBuf::from(dir_os));
            }
            Some(flag) if flag.starts_with("--add=") => {
                let dir = flag.trim_start_matches("--add=");
                if dir.is_empty() {
                    return CliAction::Error("--add requires a folder path".to_owned());
                }
                add_folders.push(PathBuf::from(dir));
            }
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
    CliAction::Launch {
        paths,
        add_folders,
        remote,
        locale,
    }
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
                   --add <dir>               Add folder to the active multi-root workspace\n\
                   --locale <tag>            Override display language (e.g. zh-cn, en, ja)\n\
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
        CliAction::Launch {
            paths,
            add_folders,
            remote,
            locale,
        } => {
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
            app.init_desktop_locale(locale.as_deref());
            app.maybe_offer_settings_import_once();
            for dir in add_folders {
                let abs = if dir.is_absolute() {
                    dir
                } else {
                    env::current_dir().map_or(dir.clone(), |cwd| cwd.join(&dir))
                };
                app.add_root_folder(abs, None);
            }
            if let Some(target) = remote {
                app.connect_remote(rscode_workbench::RemoteTransport::Ssh(target));
            }
            let options = WorkbenchApp::window_options_for_size(app.window_size.0, app.window_size.1);
            let shell = DesktopShell {
                app,
                macos_menu: MacosMenuBridge::new(),
                last_menu_fp: None,
                pending_menu_ids: Vec::new(),
            };
            match cpui::run(options, shell) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("rscode runtime error: {err}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

struct DesktopShell {
    app: WorkbenchApp,
    macos_menu: MacosMenuBridge,
    last_menu_fp: Option<u64>,
    pending_menu_ids: Vec<String>,
}

impl DesktopShell {
    fn drain_native_menu(&mut self, ui: Option<&mut Ui<'_>>) {
        self.pending_menu_ids.clear();
        self.macos_menu.drain_wire_ids(&mut self.pending_menu_ids);
        if self.pending_menu_ids.is_empty() {
            return;
        }
        let mut ids = std::mem::take(&mut self.pending_menu_ids);
        let mut ui_opt = ui;
        for raw in ids.drain(..) {
            if let Some(action) = self.app.decode_menubar_wire_id(&raw) {
                self.app.execute_menubar_action(ui_opt.as_deref_mut(), action);
            }
        }
        self.pending_menu_ids = ids;
    }

    fn sync_native_menu(&mut self, waker: cpui::Waker) {
        if !cfg!(target_os = "macos") {
            return;
        }
        let fp = self.app.menubar_state_fingerprint();
        if self.macos_menu.is_active() && self.last_menu_fp == Some(fp) {
            self.macos_menu.set_waker(waker);
            return;
        }
        let model = self.app.build_menubar_model();
        if self.macos_menu.sync_menu(&model, waker) {
            self.app.native_menubar_active = true;
            self.last_menu_fp = Some(fp);
        }
    }
}

impl App for DesktopShell {
    fn update(&mut self, app: &mut AppControl<'_>) {
        self.macos_menu.set_waker(app.waker());
        self.drain_native_menu(None);
        self.app.update(app);
    }

    fn close_requested(&mut self, window: Window) -> bool {
        self.app.close_requested(window)
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.drain_native_menu(Some(ui));
        self.sync_native_menu(ui.waker());
        self.app.ui(ui);
        if cfg!(target_os = "macos") && self.macos_menu.is_active() {
            let fp = self.app.menubar_state_fingerprint();
            if self.last_menu_fp != Some(fp) {
                let model = self.app.build_menubar_model();
                self.macos_menu.sync_menu(&model, ui.waker());
                self.last_menu_fp = Some(fp);
            }
        }
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        self.app.paint(tag, frame, rect);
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
                add_folders: Vec::new(),
                remote: None,
                locale: None,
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
                add_folders: Vec::new(),
                remote: Some(RemoteSshTarget {
                    user: Some("dev".to_owned()),
                    host: "example.com".to_owned(),
                    port: Some(2222),
                    workspace_path: "/workspace/app".to_owned(),
                }),
                locale: None,
            }
        );
        assert_eq!(
            parse_cli_args([OsString::from("--remote=ssh://box/srv/repo")]),
            CliAction::Launch {
                paths: Vec::new(),
                add_folders: Vec::new(),
                remote: Some(RemoteSshTarget {
                    user: None,
                    host: "box".to_owned(),
                    port: None,
                    workspace_path: "/srv/repo".to_owned(),
                }),
                locale: None,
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

    #[test]
    fn parses_multi_root_workspace_file_and_add_flag() {
        assert_eq!(
            parse_cli_args([OsString::from("project.code-workspace")]),
            CliAction::Launch {
                paths: vec![PathBuf::from("project.code-workspace")],
                add_folders: Vec::new(),
                remote: None,
                locale: None,
            }
        );
        assert_eq!(
            parse_cli_args([
                OsString::from("alpha"),
                OsString::from("--add"),
                OsString::from("beta"),
                OsString::from("--add=gamma"),
            ]),
            CliAction::Launch {
                paths: vec![PathBuf::from("alpha")],
                add_folders: vec![PathBuf::from("beta"), PathBuf::from("gamma")],
                remote: None,
                locale: None,
            }
        );
        assert!(matches!(
            parse_cli_args([OsString::from("--add")]),
            CliAction::Error(_)
        ));
        assert!(matches!(
            parse_cli_args([OsString::from("--add=")]),
            CliAction::Error(_)
        ));
    }

    #[test]
    fn parses_locale_flags_and_rejects_empty() {
        assert_eq!(
            parse_cli_args([OsString::from("--locale"), OsString::from("zh-cn")]),
            CliAction::Launch {
                paths: Vec::new(),
                add_folders: Vec::new(),
                remote: None,
                locale: Some("zh-cn".to_owned()),
            }
        );
        assert_eq!(
            parse_cli_args([OsString::from("--locale=ja"), OsString::from(".")]),
            CliAction::Launch {
                paths: vec![PathBuf::from(".")],
                add_folders: Vec::new(),
                remote: None,
                locale: Some("ja".to_owned()),
            }
        );
        assert!(matches!(
            parse_cli_args([OsString::from("--locale")]),
            CliAction::Error(_)
        ));
        assert!(matches!(
            parse_cli_args([OsString::from("--locale=")]),
            CliAction::Error(_)
        ));
    }
}
