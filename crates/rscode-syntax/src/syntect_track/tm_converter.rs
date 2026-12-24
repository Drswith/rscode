//! Converts TextMate `.tmLanguage.json` and XML plist `.tmLanguage` grammars into
//! `.sublime-syntax` YAML compiled by `syntect` (`default-fancy`, zero C Oniguruma FFI).

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use serde_json::{Map, Value};
use syntect::parsing::Regex as SyntectRegex;

use crate::syntect_track::TextMateError;

/// Intermediate compiled grammar metadata returned by [`convert_tm_value_to_sublime_yaml`].
pub(crate) struct ConvertedGrammar {
    pub scope_name: String,
    pub display_name: String,
    pub file_extensions: Vec<String>,
    pub sublime_yaml: String,
    pub skipped_patterns: usize,
}

/// Parses a minimal TextMate XML plist (`.tmLanguage`) into a [`serde_json::Value`].
///
/// Supports `<plist>`, `<dict>`, `<array>`, `<key>`, `<string>`, `<integer>`, `<true/>`, `<false/>`,
/// XML comments, and standard XML character entities.
pub(crate) fn parse_xml_plist_to_json(xml: &str) -> Result<Value, TextMateError> {
    let mut parser = PlistParser { src: xml, pos: 0 };
    parser.skip_ws_and_meta();
    let val = parser.parse_value()?;
    Ok(val)
}

/// Converts a TextMate grammar JSON object into `.sublime-syntax` YAML.
pub(crate) fn convert_tm_value_to_sublime_yaml(
    value: &Value,
    known_scopes: &HashMap<String, String>,
) -> Result<ConvertedGrammar, TextMateError> {
    let root = value
        .as_object()
        .ok_or_else(|| TextMateError::InvalidGrammar("grammar root must be an object".to_owned()))?;

    let scope_name = root
        .get("scopeName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| TextMateError::InvalidGrammar("missing `scopeName`".to_owned()))?;
    let clamped_scope = clamp_scope_str(scope_name);

    let display_name = root
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&clamped_scope)
        .to_owned();

    let file_extensions: Vec<String> = root
        .get("fileTypes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().trim_start_matches('.').to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let first_line_match = root
        .get("firstLineMatch")
        .and_then(Value::as_str)
        .filter(|pat| SyntectRegex::try_compile(pat).is_none());

    let mut compiler = SublimeCompiler {
        contexts: BTreeMap::new(),
        repo_map: HashMap::new(),
        known_scopes,
        next_anon_id: 0,
        skipped_patterns: 0,
    };

    // Reserve deterministic sanitized context names for every repository key first so
    // forward `#include` references resolve cleanly.
    if let Some(repo) = root.get("repository").and_then(Value::as_object) {
        for (idx, key) in repo.keys().enumerate() {
            let safe = format!("tm_repo_{idx}_{}", sanitize_ident(key));
            compiler.repo_map.insert(key.clone(), safe);
        }
        for (key, rule_val) in repo {
            let ctx_name = compiler.repo_map[key].clone();
            let mut rules = Vec::new();
            if let Some(rule_obj) = rule_val.as_object() {
                if let Some(patterns) = rule_obj.get("patterns").and_then(Value::as_array)
                    && rule_obj.get("match").is_none()
                    && rule_obj.get("begin").is_none()
                {
                    compiler.emit_pattern_list(patterns, &mut rules);
                } else {
                    compiler.emit_rule(rule_obj, &mut rules);
                }
            }
            compiler.contexts.insert(
                ctx_name,
                ContextBody {
                    meta_scope: None,
                    meta_content_scope: None,
                    rules,
                },
            );
        }
    }

    let mut main_rules = Vec::new();
    if let Some(patterns) = root.get("patterns").and_then(Value::as_array) {
        compiler.emit_pattern_list(patterns, &mut main_rules);
    }
    compiler.contexts.insert(
        "main".to_owned(),
        ContextBody {
            meta_scope: None,
            meta_content_scope: None,
            rules: main_rules,
        },
    );

    let mut yaml = String::from("%YAML 1.2\n---\n");
    let _ = writeln!(yaml, "name: {}", json_str(&display_name));
    let _ = writeln!(yaml, "scope: {}", json_str(&clamped_scope));
    if !file_extensions.is_empty() {
        let exts_json = serde_json::to_string(&file_extensions).unwrap_or_else(|_| "[]".to_owned());
        let _ = writeln!(yaml, "file_extensions: {exts_json}");
    }
    if let Some(flm) = first_line_match {
        let _ = writeln!(yaml, "first_line_match: {}", json_str(flm));
    }
    yaml.push_str("contexts:\n");
    for (ctx_name, body) in &compiler.contexts {
        let _ = writeln!(yaml, "  {ctx_name}:");
        if let Some(ms) = &body.meta_scope {
            let _ = writeln!(yaml, "    - meta_scope: {}", json_str(ms));
        }
        if let Some(mcs) = &body.meta_content_scope {
            let _ = writeln!(yaml, "    - meta_content_scope: {}", json_str(mcs));
        }
        if body.meta_scope.is_none() && body.meta_content_scope.is_none() && body.rules.is_empty() {
            yaml.push_str("    []\n");
            continue;
        }
        for rule in &body.rules {
            yaml.push_str(rule);
        }
    }

    Ok(ConvertedGrammar {
        scope_name: clamped_scope,
        display_name,
        file_extensions,
        sublime_yaml: yaml,
        skipped_patterns: compiler.skipped_patterns,
    })
}

struct ContextBody {
    meta_scope: Option<String>,
    meta_content_scope: Option<String>,
    rules: Vec<String>,
}

struct SublimeCompiler<'a> {
    contexts: BTreeMap<String, ContextBody>,
    repo_map: HashMap<String, String>,
    known_scopes: &'a HashMap<String, String>,
    next_anon_id: usize,
    skipped_patterns: usize,
}

impl<'a> SublimeCompiler<'a> {
    fn emit_pattern_list(&mut self, patterns: &[Value], out: &mut Vec<String>) {
        for item in patterns {
            if let Some(obj) = item.as_object() {
                self.emit_rule(obj, out);
            }
        }
    }

    fn emit_rule(&mut self, obj: &Map<String, Value>, out: &mut Vec<String>) {
        // 1. Include directive
        if let Some(inc) = obj.get("include").and_then(Value::as_str) {
            let target = inc.trim();
            if target == "$self" || target == "$base" {
                out.push("    - include: main\n".to_owned());
            } else if let Some(repo_key) = target.strip_prefix('#') {
                if let Some(ctx_name) = self.repo_map.get(repo_key) {
                    out.push(format!("    - include: {ctx_name}\n"));
                }
            } else {
                let scope_ref = clamp_scope_str(target);
                if self.known_scopes.contains_key(&scope_ref) {
                    out.push(format!("    - include: {}\n", json_str(&format!("scope:{scope_ref}"))));
                }
            }
            return;
        }

        // 2. Single-line `match` rule
        if let Some(pat) = obj.get("match").and_then(Value::as_str) {
            if SyntectRegex::try_compile(pat).is_some() {
                self.skipped_patterns += 1;
                return;
            }
            let mut buf = format!("    - match: {}\n", json_str(pat));
            if let Some(scope) = obj.get("name").and_then(Value::as_str) {
                let clamped = clamp_multi_scope(scope);
                if !clamped.is_empty() {
                    let _ = writeln!(buf, "      scope: {}", json_str(&clamped));
                }
            }
            if let Some(captures) = obj.get("captures").and_then(Value::as_object) {
                emit_captures(captures, &mut buf);
            }
            out.push(buf);
            return;
        }

        // 3. Multi-line `begin` / `end` region rule
        if let (Some(begin), Some(end)) = (
            obj.get("begin").and_then(Value::as_str),
            obj.get("end").and_then(Value::as_str),
        ) {
            if SyntectRegex::try_compile(begin).is_some() {
                self.skipped_patterns += 1;
                return;
            }
            let end_has_backref = contains_numeric_backref(end);
            if !end_has_backref && SyntectRegex::try_compile(end).is_some() {
                self.skipped_patterns += 1;
                return;
            }

            let anon_id = self.next_anon_id;
            self.next_anon_id += 1;
            let ctx_name = format!("tm_region_{anon_id}");

            let mut ctx_rules = Vec::new();
            // Emit end rule first so nested delimiters terminate cleanly (if no backref failure).
            let mut end_buf = format!("    - match: {}\n", json_str(end));
            if let Some(end_caps) = obj
                .get("endCaptures")
                .or_else(|| obj.get("captures"))
                .and_then(Value::as_object)
            {
                emit_captures(end_caps, &mut end_buf);
            }
            end_buf.push_str("      pop: true\n");
            if !end_has_backref {
                ctx_rules.push(end_buf);
            }
            if let Some(nested) = obj.get("patterns").and_then(Value::as_array) {
                self.emit_pattern_list(nested, &mut ctx_rules);
            }
            if end_has_backref {
                // Skip backref end regexes that syntect rejects without a concrete match region.
                ctx_rules.push("    - match: '$'\n      pop: true\n".to_owned());
            }

            let meta_scope = obj
                .get("name")
                .and_then(Value::as_str)
                .map(clamp_multi_scope)
                .filter(|s| !s.is_empty());
            let meta_content_scope = obj
                .get("contentName")
                .and_then(Value::as_str)
                .map(clamp_multi_scope)
                .filter(|s| !s.is_empty());

            self.contexts.insert(
                ctx_name.clone(),
                ContextBody {
                    meta_scope,
                    meta_content_scope,
                    rules: ctx_rules,
                },
            );

            let mut buf = format!("    - match: {}\n", json_str(begin));
            if let Some(begin_caps) = obj
                .get("beginCaptures")
                .or_else(|| obj.get("captures"))
                .and_then(Value::as_object)
            {
                emit_captures(begin_caps, &mut buf);
            }
            let _ = writeln!(buf, "      push: {ctx_name}");
            out.push(buf);
            return;
        }

        // 4. Container rule with nested `patterns` only.
        if let Some(patterns) = obj.get("patterns").and_then(Value::as_array) {
            self.emit_pattern_list(patterns, out);
        }
    }
}

fn emit_captures(captures: &Map<String, Value>, buf: &mut String) {
    let mut entries: Vec<(usize, String)> = Vec::new();
    for (k, v) in captures {
        let Ok(idx) = k.parse::<usize>() else {
            continue;
        };
        if let Some(name) = v
            .as_object()
            .and_then(|o| o.get("name"))
            .and_then(Value::as_str)
        {
            let clamped = clamp_multi_scope(name);
            if !clamped.is_empty() {
                entries.push((idx, clamped));
            }
        }
    }
    if entries.is_empty() {
        return;
    }
    entries.sort_by_key(|(idx, _)| *idx);
    buf.push_str("      captures:\n");
    for (idx, scope) in entries {
        let _ = writeln!(buf, "        {idx}: {}", json_str(&scope));
    }
}

fn contains_numeric_backref(pattern: &str) -> bool {
    let bytes = pattern.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'\\' {
            if bytes[i + 1].is_ascii_digit() && bytes[i + 1] != b'0' {
                return true;
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    false
}

/// Limits a single TextMate scope to at most 8 dot-separated atoms (syntect's hard limit).
fn clamp_scope_str(scope: &str) -> String {
    let trimmed = scope.trim();
    let mut atoms = trimmed.split('.').filter(|a| !a.is_empty());
    let mut out = String::new();
    for (i, atom) in atoms.by_ref().take(8).enumerate() {
        if i > 0 {
            out.push('.');
        }
        out.push_str(atom);
    }
    out
}

fn clamp_multi_scope(raw: &str) -> String {
    raw.split_whitespace()
        .map(clamp_scope_str)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn sanitize_ident(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    out
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_owned())
}

// ---------------------------------------------------------------------------
// Minimal pure-Rust XML plist parser for legacy `.tmLanguage` grammars
// ---------------------------------------------------------------------------

struct PlistParser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> PlistParser<'a> {
    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn skip_ws_and_meta(&mut self) {
        loop {
            let trimmed = self.rest().trim_start();
            self.pos = self.src.len() - trimmed.len();
            if self.rest().starts_with("<?") {
                if let Some(end) = self.rest().find("?>") {
                    self.pos += end + 2;
                    continue;
                }
            } else if self.rest().starts_with("<!") {
                if self.rest().starts_with("<!--") {
                    if let Some(end) = self.rest().find("-->") {
                        self.pos += end + 3;
                        continue;
                    }
                } else if let Some(end) = self.rest().find('>') {
                    self.pos += end + 1;
                    continue;
                }
            } else if self.rest().starts_with("<plist") {
                if let Some(end) = self.rest().find('>') {
                    self.pos += end + 1;
                    continue;
                }
            } else if self.rest().starts_with("</plist>") {
                self.pos += 8;
                continue;
            }
            break;
        }
    }

    fn parse_value(&mut self) -> Result<Value, TextMateError> {
        self.skip_ws_and_meta();
        if self.rest().starts_with("<dict/>") {
            self.pos += 7;
            return Ok(Value::Object(Map::new()));
        }
        if self.rest().starts_with("<dict>") {
            self.pos += 6;
            let mut map = Map::new();
            loop {
                self.skip_ws_and_meta();
                if self.rest().starts_with("</dict>") {
                    self.pos += 7;
                    break;
                }
                if !self.rest().starts_with("<key>") {
                    return Err(TextMateError::InvalidGrammar(
                        "expected <key> inside plist <dict>".to_owned(),
                    ));
                }
                let key = self.parse_text_tag("key")?;
                let val = self.parse_value()?;
                map.insert(key, val);
            }
            return Ok(Value::Object(map));
        }
        if self.rest().starts_with("<array/>") {
            self.pos += 8;
            return Ok(Value::Array(Vec::new()));
        }
        if self.rest().starts_with("<array>") {
            self.pos += 7;
            let mut arr = Vec::new();
            loop {
                self.skip_ws_and_meta();
                if self.rest().starts_with("</array>") {
                    self.pos += 8;
                    break;
                }
                arr.push(self.parse_value()?);
            }
            return Ok(Value::Array(arr));
        }
        if self.rest().starts_with("<string/>") {
            self.pos += 9;
            return Ok(Value::String(String::new()));
        }
        if self.rest().starts_with("<string>") {
            return Ok(Value::String(self.parse_text_tag("string")?));
        }
        if self.rest().starts_with("<integer>") {
            let text = self.parse_text_tag("integer")?;
            let num = text.trim().parse::<i64>().unwrap_or(0);
            return Ok(Value::Number(num.into()));
        }
        if self.rest().starts_with("<true/>") {
            self.pos += 7;
            return Ok(Value::Bool(true));
        }
        if self.rest().starts_with("<false/>") {
            self.pos += 8;
            return Ok(Value::Bool(false));
        }
        Err(TextMateError::InvalidGrammar(format!(
            "unsupported plist element near: {:?}",
            self.rest().chars().take(32).collect::<String>()
        )))
    }

    fn parse_text_tag(&mut self, tag: &str) -> Result<String, TextMateError> {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        if !self.rest().starts_with(&open) {
            return Err(TextMateError::InvalidGrammar(format!("expected {open}")));
        }
        self.pos += open.len();
        let Some(end) = self.rest().find(&close) else {
            return Err(TextMateError::InvalidGrammar(format!("missing {close}")));
        };
        let raw = &self.rest()[..end];
        self.pos += end + close.len();
        Ok(decode_xml_entities(raw))
    }
}

fn decode_xml_entities(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_owned();
    }
    raw.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}
