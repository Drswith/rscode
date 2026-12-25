//! Static architecture DAG & `#![forbid(unsafe_code)]` enforcement test (M0-AC1).

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root must exist")
        .to_path_buf()
}

#[test]
fn enforces_eight_crate_dag_and_forbid_unsafe_boundaries() {
    let root = workspace_root();
    let expected_crates = [
        ("rscode-core", true, false),
        ("rscode-syntax", true, false),
        ("rscode-theme", true, false),
        ("rscode-vsix", true, false),
        ("rscode-workspace", true, false),
        ("rscode-terminal", false, false), // sole crate permitted controlled OS PTY unsafe in M3
        ("rscode-lsp", true, false),       // headless stdio JSON-RPC LSP client in M4
        ("rscode-dap", true, false),       // headless stdio DAP client in M8
        ("rscode-ext-host", true, false),  // headless extension host & wasmi sandbox in M9
        ("rscode-server", true, false),    // headless static musl SSH remote server in M9
        ("rscode-workbench", true, true),  // sole UI library crate permitted cpui* dependencies
        ("rscode", false, true),           // binary entrypoint permitted cpui/cpui-desktop; unsafe isolated to src/macos_menu/
        ("xtask", true, false),            // headless cross-platform packaging CLI (M6 DRS-308)
    ];

    for (crate_name, must_forbid_unsafe, may_depend_on_cpui) in expected_crates {
        let crate_dir = root.join("crates").join(crate_name);
        let manifest_path = crate_dir.join("Cargo.toml");
        assert!(
            manifest_path.is_file(),
            "missing expected workspace crate manifest: {}",
            manifest_path.display()
        );
        let manifest = fs::read_to_string(&manifest_path).unwrap();

        if !may_depend_on_cpui {
            for forbidden_ui_dep in ["cpui", "cpui-render", "cpui-desktop", "cpui-icons"] {
                assert!(
                    !manifest.contains(forbidden_ui_dep),
                    "headless crate `{crate_name}` must not depend on `{forbidden_ui_dep}`"
                );
            }
        }

        let entry_rs = if crate_dir.join("src/lib.rs").is_file() {
            crate_dir.join("src/lib.rs")
        } else {
            crate_dir.join("src/main.rs")
        };
        let src = fs::read_to_string(&entry_rs).unwrap();
        if must_forbid_unsafe {
            assert!(
                src.contains("#![forbid(unsafe_code)]"),
                "crate `{crate_name}` must declare `#![forbid(unsafe_code)]` in {}",
                entry_rs.display()
            );
        } else if crate_name == "rscode" {
            assert!(
                src.contains("#![deny(unsafe_code)]"),
                "crate `rscode` must declare `#![deny(unsafe_code)]` in {}",
                entry_rs.display()
            );
        }
    }

    // Verify compliance artifacts exist at repository root.
    for required_file in [
        "LICENSE",
        "NOTICE",
        "deny.toml",
        "docs/ARCHITECTURE.md",
        "docs/ADR-0001-pure-cpu-and-clean-room-baselines.md",
    ] {
        assert!(
            root.join(required_file).is_file(),
            "missing required M0 artifact: {required_file}"
        );
    }
}

struct DenyPolicy {
    allowed_licenses: HashSet<String>,
    denied_crates: HashSet<String>,
}

fn parse_deny_toml(raw: &str) -> DenyPolicy {
    let mut allowed_licenses = HashSet::new();
    let mut denied_crates = HashSet::new();
    let mut section = "";
    let mut in_allow_array = false;
    let mut in_deny_array = false;

    for raw_line in raw.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line;
            in_allow_array = false;
            in_deny_array = false;
            continue;
        }

        if section == "[licenses]" {
            if line.starts_with("allow") && line.contains('[') {
                in_allow_array = true;
                extract_quoted_strings(line, &mut allowed_licenses);
                if line.contains(']') {
                    in_allow_array = false;
                }
                continue;
            }
            if in_allow_array {
                extract_quoted_strings(line, &mut allowed_licenses);
                if line.contains(']') {
                    in_allow_array = false;
                }
            }
        } else if section == "[bans]" {
            if line.starts_with("deny") && line.contains('[') {
                in_deny_array = true;
                extract_denied_crate_names(line, &mut denied_crates);
                if line.contains(']') {
                    in_deny_array = false;
                }
                continue;
            }
            if in_deny_array {
                extract_denied_crate_names(line, &mut denied_crates);
                if line.contains(']') {
                    in_deny_array = false;
                }
            }
        }
    }

    DenyPolicy {
        allowed_licenses,
        denied_crates,
    }
}

fn extract_quoted_strings(line: &str, out: &mut HashSet<String>) {
    let mut rest = line;
    while let Some(start) = rest.find('"') {
        let after_start = &rest[start + 1..];
        let Some(end) = after_start.find('"') else {
            break;
        };
        let value = after_start[..end].trim();
        if !value.is_empty() {
            out.insert(value.to_owned());
        }
        rest = &after_start[end + 1..];
    }
}

fn extract_denied_crate_names(line: &str, out: &mut HashSet<String>) {
    let mut rest = line;
    while let Some(name_pos) = rest.find("name") {
        let after_name = &rest[name_pos + 4..];
        let Some(eq_pos) = after_name.find('=') else {
            break;
        };
        let after_eq = after_name[eq_pos + 1..].trim_start();
        if let Some(quoted) = after_eq.strip_prefix('"')
            && let Some(end) = quoted.find('"')
        {
            out.insert(quoted[..end].trim().to_owned());
            rest = &quoted[end + 1..];
            continue;
        }
        rest = after_eq;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SpdxToken {
    LParen,
    RParen,
    And,
    Or,
    With,
    Ident(String),
}

fn tokenize_spdx(expr: &str) -> Vec<SpdxToken> {
    let mut tokens = Vec::new();
    let bytes = expr.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
        } else if b == b'(' {
            tokens.push(SpdxToken::LParen);
            i += 1;
        } else if b == b')' {
            tokens.push(SpdxToken::RParen);
            i += 1;
        } else if b == b'/' {
            // Legacy slash-separated dual-license syntax behaves like `OR`.
            tokens.push(SpdxToken::Or);
            i += 1;
        } else {
            let start = i;
            while i < bytes.len()
                && !bytes[i].is_ascii_whitespace()
                && !matches!(bytes[i], b'(' | b')' | b'/')
            {
                i += 1;
            }
            let word = &expr[start..i];
            match word {
                "AND" => tokens.push(SpdxToken::And),
                "OR" => tokens.push(SpdxToken::Or),
                "WITH" => tokens.push(SpdxToken::With),
                _ => tokens.push(SpdxToken::Ident(word.to_owned())),
            }
        }
    }
    tokens
}

struct SpdxParser<'a> {
    tokens: &'a [SpdxToken],
    pos: usize,
    allowed: &'a HashSet<String>,
}

impl<'a> SpdxParser<'a> {
    fn peek(&self) -> Option<&'a SpdxToken> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&'a SpdxToken> {
        let tok = self.tokens.get(self.pos)?;
        self.pos += 1;
        Some(tok)
    }

    fn parse_or(&mut self) -> Result<bool, String> {
        let mut val = self.parse_and()?;
        while matches!(self.peek(), Some(SpdxToken::Or)) {
            self.next();
            let rhs = self.parse_and()?;
            val = val || rhs;
        }
        Ok(val)
    }

    fn parse_and(&mut self) -> Result<bool, String> {
        let mut val = self.parse_primary()?;
        while matches!(self.peek(), Some(SpdxToken::And)) {
            self.next();
            let rhs = self.parse_primary()?;
            val = val && rhs;
        }
        Ok(val)
    }

    fn parse_primary(&mut self) -> Result<bool, String> {
        match self.next() {
            Some(SpdxToken::LParen) => {
                let inner = self.parse_or()?;
                match self.next() {
                    Some(SpdxToken::RParen) => Ok(inner),
                    other => Err(format!("expected `)`, found {other:?}")),
                }
            }
            Some(SpdxToken::Ident(id)) => {
                if matches!(self.peek(), Some(SpdxToken::With)) {
                    self.next();
                    let Some(SpdxToken::Ident(exc)) = self.next() else {
                        return Err(format!("expected exception identifier after `{id} WITH`"));
                    };
                    let combined = format!("{id} WITH {exc}");
                    Ok(self.allowed.contains(&combined))
                } else {
                    Ok(self.allowed.contains(id))
                }
            }
            other => Err(format!("unexpected SPDX token: {other:?}")),
        }
    }
}

fn spdx_is_allowed(expr: &str, allowed: &HashSet<String>) -> Result<bool, String> {
    let tokens = tokenize_spdx(expr);
    if tokens.is_empty() {
        return Err("empty SPDX expression".to_owned());
    }
    let mut parser = SpdxParser {
        tokens: &tokens,
        pos: 0,
        allowed,
    };
    let ok = parser.parse_or()?;
    if parser.pos != tokens.len() {
        return Err(format!("trailing SPDX tokens at index {}", parser.pos));
    }
    Ok(ok)
}

#[test]
fn enforces_deny_toml_licenses_and_zero_gpu_webview_bans() {
    let root = workspace_root();
    let deny_raw = fs::read_to_string(root.join("deny.toml")).expect("deny.toml must be readable");
    let policy = parse_deny_toml(&deny_raw);

    assert!(
        policy.allowed_licenses.contains("Apache-2.0") && policy.allowed_licenses.contains("MIT"),
        "failed to parse [licenses].allow from deny.toml"
    );
    assert!(
        policy.denied_crates.contains("wgpu") && policy.denied_crates.contains("wry"),
        "failed to parse [bans].deny from deny.toml"
    );

    let output = Command::new(env!("CARGO"))
        .arg("metadata")
        .arg("--format-version")
        .arg("1")
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .output()
        .expect("failed to execute cargo metadata");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let meta: Value = serde_json::from_slice(&output.stdout).expect("invalid cargo metadata JSON");
    let workspace_members: HashSet<&str> = meta["workspace_members"]
        .as_array()
        .expect("workspace_members array missing")
        .iter()
        .filter_map(Value::as_str)
        .collect();

    let packages = meta["packages"]
        .as_array()
        .expect("packages array missing");

    let mut banned_violations = Vec::new();
    let mut license_violations = Vec::new();

    for pkg in packages {
        let id = pkg["id"].as_str().unwrap_or_default();
        if workspace_members.contains(id) {
            continue;
        }
        let name = pkg["name"].as_str().unwrap_or_default();
        let version = pkg["version"].as_str().unwrap_or_default();

        if policy.denied_crates.contains(name) {
            banned_violations.push(format!("{name} {version}"));
        }

        let license_expr = pkg["license"].as_str().map(str::trim).unwrap_or("");
        if license_expr.is_empty() {
            license_violations.push(format!("{name} {version}: missing SPDX license field"));
            continue;
        }
        match spdx_is_allowed(license_expr, &policy.allowed_licenses) {
            Ok(true) => {}
            Ok(false) => {
                license_violations.push(format!("{name} {version}: disallowed license `{license_expr}`"));
            }
            Err(err) => {
                license_violations.push(format!(
                    "{name} {version}: unparseable license `{license_expr}` ({err})"
                ));
            }
        }
    }

    assert!(
        banned_violations.is_empty(),
        "banned GPU/WebView crate(s) found in dependency graph:\n{}",
        banned_violations.join("\n")
    );
    assert!(
        license_violations.is_empty(),
        "disallowed or missing license(s) found in dependency graph:\n{}",
        license_violations.join("\n")
    );
}
