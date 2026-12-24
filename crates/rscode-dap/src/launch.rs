//! `.vscode/launch.json` JSONC parser, `${workspaceFolder}` substitution,
//! adapter type mapping, and Windows verbatim prefix normalization.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rscode_theme::strip_jsonc;
use serde_json::{Map, Value};

use crate::{DapError, DapLaunchConfig, DapRequestKind};

/// Strips Windows extended-length verbatim path prefixes (`\\?\` and `\\?\UNC\`)
/// before passing paths to external debug adapter child processes.
#[must_use]
pub fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    let Some(raw) = path.to_str() else {
        return path.to_path_buf();
    };
    PathBuf::from(strip_windows_verbatim_str(raw))
}

/// String-level helper for [`strip_windows_verbatim_prefix`], testable on all platforms.
pub(crate) fn strip_windows_verbatim_str(raw: &str) -> String {
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}");
    }
    if let Some(unc) = raw.strip_prefix("//?/UNC/") {
        return format!("//{unc}");
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        return rest.to_owned();
    }
    if let Some(rest) = raw.strip_prefix("//?/") {
        return rest.to_owned();
    }
    raw.to_owned()
}

/// Loads and parses `<workspace_root>/.vscode/launch.json` if present.
///
/// Returns an empty `Vec` when `.vscode/launch.json` does not exist.
pub fn load_launch_configs(workspace_root: &Path) -> Result<Vec<DapLaunchConfig>, DapError> {
    let path = workspace_root.join(".vscode").join("launch.json");
    match fs::read_to_string(&path) {
        Ok(raw) => parse_launch_json(&raw, workspace_root),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(DapError::Io(err)),
    }
}

/// Parses a VS Code `.vscode/launch.json` (JSONC) string and resolves `${workspaceFolder}`
/// substitutions against `workspace_root`.
pub fn parse_launch_json(
    jsonc: &str,
    workspace_root: &Path,
) -> Result<Vec<DapLaunchConfig>, DapError> {
    let stripped = strip_jsonc(jsonc);
    let root_value: Value = serde_json::from_str(&stripped)?;
    let root_obj = root_value.as_object().ok_or_else(|| {
        DapError::InvalidLaunchConfig("launch.json root value must be an object".to_owned())
    })?;

    let Some(configs_val) = root_obj.get("configurations") else {
        return Ok(Vec::new());
    };
    let configs_arr = configs_val.as_array().ok_or_else(|| {
        DapError::InvalidLaunchConfig("`configurations` must be an array".to_owned())
    })?;

    let clean_ws = strip_windows_verbatim_prefix(workspace_root);
    let ws_str = clean_ws.to_string_lossy().into_owned();

    let mut out = Vec::with_capacity(configs_arr.len());
    for (idx, raw_entry) in configs_arr.iter().enumerate() {
        let substituted = substitute_workspace_folder(raw_entry, &ws_str);
        let entry = substituted.as_object().ok_or_else(|| {
            DapError::InvalidLaunchConfig(format!(
                "configuration entry #{idx} must be a JSON object"
            ))
        })?;

        let adapter_type = entry
            .get("type")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DapError::InvalidLaunchConfig(format!(
                    "configuration entry #{idx} is missing a non-empty `type` field"
                ))
            })?;

        let request_raw = entry
            .get("request")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("launch");
        let request = match request_raw.to_ascii_lowercase().as_str() {
            "launch" => DapRequestKind::Launch,
            "attach" => DapRequestKind::Attach,
            other => {
                return Err(DapError::InvalidLaunchConfig(format!(
                    "configuration entry #{idx} has unsupported request kind `{other}`"
                )));
            }
        };

        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(adapter_type)
            .to_owned();

        let (default_prog, default_args) = map_adapter_type(adapter_type);
        let adapter_program = entry
            .get("adapterProgram")
            .or_else(|| entry.get("adapter"))
            .and_then(Value::as_str)
            .map(strip_windows_verbatim_str)
            .unwrap_or(default_prog);

        let adapter_args = match entry.get("adapterArgs") {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(Value::as_str)
                .map(strip_windows_verbatim_str)
                .collect(),
            _ => default_args,
        };

        let mut args_map: Map<String, Value> = entry.clone();
        args_map.remove("adapterProgram");
        args_map.remove("adapterArgs");
        args_map.remove("adapter");
        normalize_path_fields(&mut args_map);

        out.push(DapLaunchConfig {
            name,
            adapter_program,
            adapter_args,
            request,
            launch_arguments: Value::Object(args_map),
        });
    }

    Ok(out)
}

fn map_adapter_type(adapter_type: &str) -> (String, Vec<String>) {
    match adapter_type.to_ascii_lowercase().as_str() {
        "lldb" | "codelldb" => ("codelldb".to_owned(), Vec::new()),
        "python" => ("debugpy".to_owned(), Vec::new()),
        "go" => ("dlv".to_owned(), vec!["dap".to_owned()]),
        other => (other.to_owned(), Vec::new()),
    }
}

fn substitute_workspace_folder(value: &Value, workspace_folder: &str) -> Value {
    match value {
        Value::String(s) => Value::String(s.replace("${workspaceFolder}", workspace_folder)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| substitute_workspace_folder(item, workspace_folder))
                .collect(),
        ),
        Value::Object(map) => {
            let mut out = Map::with_capacity(map.len());
            for (k, v) in map {
                out.insert(k.clone(), substitute_workspace_folder(v, workspace_folder));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

pub(crate) fn normalize_path_fields(map: &mut Map<String, Value>) {
    for key in ["program", "cwd", "workspaceFolder", "sourceFile"] {
        if let Some(Value::String(s)) = map.get_mut(key) {
            *s = strip_windows_verbatim_str(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jsonc_launch_file_with_workspace_substitution_and_adapter_mapping() {
        let jsonc = r#"{
            // VS Code debug configuration
            "version": "0.2.0",
            "configurations": [
                {
                    "name": "Debug Rust",
                    "type": "lldb",
                    "request": "launch",
                    "program": "${workspaceFolder}/target/debug/app",
                    "cwd": "${workspaceFolder}",
                    "args": ["--root", "${workspaceFolder}/data",],
                },
                {
                    "name": "Debug Python",
                    "type": "python",
                    "request": "launch",
                    "program": "${workspaceFolder}/main.py",
                },
                {
                    "name": "Attach Go",
                    "type": "go",
                    "request": "attach",
                    "mode": "remote",
                },
                {
                    "name": "CodeLLDB Direct",
                    "type": "codelldb",
                    "request": "launch",
                    "program": "${workspaceFolder}/bin/demo",
                },
            ],
        }"#;

        let configs = parse_launch_json(jsonc, Path::new("/Users/dev/project")).unwrap();
        assert_eq!(configs.len(), 4);

        assert_eq!(configs[0].name, "Debug Rust");
        assert_eq!(configs[0].adapter_program, "codelldb");
        assert!(configs[0].adapter_args.is_empty());
        assert_eq!(configs[0].request, DapRequestKind::Launch);
        assert_eq!(
            configs[0].launch_arguments["program"],
            "/Users/dev/project/target/debug/app"
        );
        assert_eq!(configs[0].launch_arguments["cwd"], "/Users/dev/project");
        assert_eq!(
            configs[0].launch_arguments["args"][1],
            "/Users/dev/project/data"
        );

        assert_eq!(configs[1].adapter_program, "debugpy");
        assert!(configs[1].adapter_args.is_empty());
        assert_eq!(
            configs[1].launch_arguments["program"],
            "/Users/dev/project/main.py"
        );

        assert_eq!(configs[2].adapter_program, "dlv");
        assert_eq!(configs[2].adapter_args, vec!["dap"]);
        assert_eq!(configs[2].request, DapRequestKind::Attach);

        assert_eq!(configs[3].adapter_program, "codelldb");
    }

    #[test]
    fn strips_windows_verbatim_prefixes_in_paths_and_substitution() {
        assert_eq!(
            strip_windows_verbatim_str(r"\\?\C:\Users\dev\repo"),
            r"C:\Users\dev\repo"
        );
        assert_eq!(
            strip_windows_verbatim_str(r"\\?\UNC\server\share\dir"),
            r"\\server\share\dir"
        );

        let jsonc = r#"{
            "configurations": [
                {
                    "name": "Win Rust",
                    "type": "lldb",
                    "request": "launch",
                    "program": "${workspaceFolder}/target/debug/app.exe",
                    "cwd": "\\\\?\\C:\\Users\\dev\\repo",
                }
            ]
        }"#;
        let configs = parse_launch_json(jsonc, Path::new(r"\\?\C:\Users\dev\repo")).unwrap();
        assert_eq!(
            configs[0].launch_arguments["program"],
            r"C:\Users\dev\repo/target/debug/app.exe"
        );
        assert_eq!(configs[0].launch_arguments["cwd"], r"C:\Users\dev\repo");
    }

    #[test]
    fn rejects_invalid_request_kind_and_missing_type() {
        let bad_req = r#"{ "configurations": [{ "type": "lldb", "request": "restart" }] }"#;
        assert!(matches!(
            parse_launch_json(bad_req, Path::new("/Users/dev")),
            Err(DapError::InvalidLaunchConfig(_))
        ));

        let no_type = r#"{ "configurations": [{ "name": "Oops", "request": "launch" }] }"#;
        assert!(matches!(
            parse_launch_json(no_type, Path::new("/Users/dev")),
            Err(DapError::InvalidLaunchConfig(_))
        ));
    }
}
