//! Zero-restart hot-reload asset store for installed declarative `.vsix` packages (M7, `ADR-0002`).
//!
//! Pre-parses themes, SVG icon themes, pure-Rust `syntect` TextMate grammars,
//! `language-configuration.json` rules, and `snippets/*.json` on package mount so
//! switching/enabling/disabling applies to the workbench in a single frame (`< 2 ms`).

use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use ropey::Rope;
use rscode_core::BufferId;
use rscode_syntax::syntect_track::{SyntaxEngineTrack, TextMateGrammarRegistry};
use rscode_syntax::{LanguageId, SyntaxSnapshot};
use rscode_theme::{RgbaBitmap, SvgIconCache, ThemePackage, VsCodeIconTheme};
use rscode_vsix::{
    InstalledVsixPackage, LanguageConfiguration, SnippetDefinition,
    load_language_configuration_path, load_snippets_path,
};

/// Pre-loaded raw grammar payload retained so disabling/uninstalling cleanly rebuilds `TextMateGrammarRegistry`.
#[derive(Clone, Debug)]
pub(crate) struct LoadedGrammarSource {
    raw: String,
    is_json: bool,
    scope_name: String,
    language_id: Option<String>,
    extensions: Vec<String>,
    filenames: Vec<String>,
}

/// Pre-loaded icon theme assets (dark + light variants and rasterized SVG keys).
#[derive(Clone, Debug)]
pub struct LoadedIconTheme {
    /// Unique icon theme identifier.
    pub id: String,
    /// Display label.
    pub label: String,
    /// Resolved icon theme for dark workbench appearances.
    pub dark: VsCodeIconTheme,
    /// Resolved icon theme for light workbench appearances.
    pub light: VsCodeIconTheme,
    /// Cache keys inserted into [`HotReloadState::svg_cache`] for this icon theme.
    pub bitmap_keys: Vec<u32>,
}

/// All declarative assets extracted and pre-parsed from one installed `.vsix` package.
#[derive(Clone, Debug)]
pub struct MountedPackageAssets {
    /// Normalized lowercase `<publisher>.<name>` key.
    pub ext_key: String,
    /// Contributed color themes ready to register into `ThemeRegistry`.
    pub themes: Vec<ThemePackage>,
    /// Contributed icon themes (already rasterized via `zeno` into `svg_cache`).
    pub icon_themes: Vec<LoadedIconTheme>,
    /// Contributed TextMate grammar sources (`syntect default-fancy`).
    pub(crate) grammars: Vec<LoadedGrammarSource>,
    /// Contributed language IDs mapped to their `language-configuration.json`.
    pub lang_configs: Vec<(String, LanguageConfiguration)>,
    /// File extensions (lowercase, without leading `.`) mapped to language IDs.
    pub ext_to_lang: Vec<(String, String)>,
    /// Exact filenames (lowercase) mapped to language IDs.
    pub filename_to_lang: Vec<(String, String)>,
    /// Contributed snippet definitions `(optional language_id, definitions)`.
    pub snippets: Vec<(Option<String>, Vec<SnippetDefinition>)>,
    /// Pre-rasterized SVG RGBA bitmaps `(cache_key, bitmap)` produced off the UI thread.
    pub pre_rasterized: Vec<(u32, RgbaBitmap)>,
}

/// Summary of hot-reloadable assets currently active in the workbench.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HotReloadSummary {
    /// Number of mounted enabled extensions.
    pub mounted_extensions: usize,
    /// Number of active extension color themes registered in `ThemeRegistry`.
    pub theme_count: usize,
    /// Number of active extension icon themes loaded.
    pub icon_theme_count: usize,
    /// Number of active TextMate grammars compiled in `syntect`.
    pub grammar_count: usize,
    /// Number of active `language-configuration.json` definitions.
    pub language_config_count: usize,
    /// Number of active snippet definitions.
    pub snippet_count: usize,
}

/// Manages mounted `.vsix` declarative contributions and provides O(1) runtime lookups.
#[derive(Default)]
pub struct HotReloadState {
    mounted: HashMap<String, MountedPackageAssets>,
    mount_order: Vec<String>,
    /// Shared CPU SVG bitmap cache populated offscreen during icon-theme mount.
    pub svg_cache: SvgIconCache,
    /// Active pure-Rust `syntect` (`default-fancy`) grammar registry rebuilt on mount/unmount.
    pub tm_registry: TextMateGrammarRegistry,
    /// Immutable compiled snapshot shared lock-free with `SyntaxWorker`.
    tm_registry_arc: Option<Arc<TextMateGrammarRegistry>>,
    /// Active icon theme ID contributed by an extension (`None` = built-in Seti).
    pub active_icon_theme_id: Option<String>,
    /// Active `language-configuration.json` rules keyed by lowercase language ID.
    lang_configs: HashMap<String, LanguageConfiguration>,
    /// Lowercase extension (without `.`) -> lowercase language ID.
    ext_to_lang: HashMap<String, String>,
    /// Lowercase exact filename -> lowercase language ID.
    filename_to_lang: HashMap<String, String>,
    /// Active snippet definitions keyed by lowercase language ID (empty key = global snippets).
    snippets_by_lang: HashMap<String, Vec<SnippetDefinition>>,
}

impl HotReloadState {
    /// Creates an empty [`HotReloadState`] with zero heap work.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Pre-parses all declarative contributions of `pkg` from disk (safe to run on a worker thread).
    #[must_use]
    pub fn load_package_assets(
        pkg: &InstalledVsixPackage,
        svg_cache: &mut SvgIconCache,
    ) -> MountedPackageAssets {
        let ext_dir = pkg.install_dir.join("extension");
        let ext_key = pkg.id.dir_key();

        let mut ext_to_lang_map: HashMap<String, (Vec<String>, Vec<String>)> = HashMap::new();
        let mut ext_to_lang = Vec::new();
        let mut filename_to_lang = Vec::new();
        let mut lang_configs = Vec::new();

        for lang in &pkg.contributes.languages {
            let lang_id = lang.id.trim().to_ascii_lowercase();
            if lang_id.is_empty() {
                continue;
            }
            let entry = ext_to_lang_map.entry(lang_id.clone()).or_default();
            for ext in &lang.extensions {
                let norm = ext.trim().trim_start_matches('.').to_ascii_lowercase();
                if !norm.is_empty() {
                    entry.0.push(norm.clone());
                    ext_to_lang.push((norm, lang_id.clone()));
                }
            }
            for fname in &lang.filenames {
                let norm = fname.trim().to_ascii_lowercase();
                if !norm.is_empty() {
                    entry.1.push(norm.clone());
                    filename_to_lang.push((norm, lang_id.clone()));
                }
            }
            if let Some(cfg_rel) = &lang.configuration
                && let Some(cfg_path) = resolve_ext_path(&ext_dir, cfg_rel)
                && let Ok(cfg) = load_language_configuration_path(&cfg_path)
            {
                lang_configs.push((lang_id, cfg));
            }
        }

        let mut themes = Vec::new();
        for contrib in &pkg.contributes.themes {
            let Some(path) = resolve_ext_path(&ext_dir, &contrib.path) else {
                continue;
            };
            let Ok(mut theme) = ThemePackage::load_from_path(&path) else {
                continue;
            };
            let raw_id = contrib
                .id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    if contrib.label.trim().is_empty() {
                        &theme.id
                    } else {
                        contrib.label.as_str()
                    }
                });
            theme.id = normalize_theme_id(&ext_key, raw_id);
            if !contrib.label.trim().is_empty() {
                theme.label = contrib.label.clone();
            }
            match contrib.ui_theme.as_str() {
                "vs" | "hc-light" => theme.is_dark = false,
                "vs-dark" | "hc-black" => theme.is_dark = true,
                _ => {}
            }
            themes.push(theme);
        }

        let mut icon_themes = Vec::new();
        let mut pre_rasterized = Vec::new();
        for contrib in &pkg.contributes.icon_themes {
            let Some(path) = resolve_ext_path(&ext_dir, &contrib.path) else {
                continue;
            };
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let base_dir = path.parent();
            let before_len = svg_cache.len();
            let Ok(dark) =
                VsCodeIconTheme::from_icon_theme_jsonc(&raw, base_dir, true, Some(svg_cache))
            else {
                continue;
            };
            let Ok(light) =
                VsCodeIconTheme::from_icon_theme_jsonc(&raw, base_dir, false, Some(svg_cache))
            else {
                continue;
            };
            let bitmap_keys = collect_cpu_bitmap_keys(&dark, &light, before_len, svg_cache);
            for &key in &bitmap_keys {
                if let Some(bmp) = svg_cache.get(key) {
                    pre_rasterized.push((key, bmp.clone()));
                }
            }
            let id = if contrib.id.trim().is_empty() {
                normalize_theme_id(&ext_key, "icons")
            } else {
                normalize_theme_id(&ext_key, &contrib.id)
            };
            let label = if contrib.label.trim().is_empty() {
                pkg.display_name.clone()
            } else {
                contrib.label.clone()
            };
            icon_themes.push(LoadedIconTheme {
                id,
                label,
                dark,
                light,
                bitmap_keys,
            });
        }

        let mut grammars = Vec::new();
        for contrib in &pkg.contributes.grammars {
            let Some(path) = resolve_ext_path(&ext_dir, &contrib.path) else {
                continue;
            };
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let is_json = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                || raw.trim_start().starts_with('{');
            let lang_id = contrib
                .language
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty());
            let (extensions, filenames) = lang_id
                .as_ref()
                .and_then(|id| ext_to_lang_map.get(id))
                .cloned()
                .unwrap_or_default();
            grammars.push(LoadedGrammarSource {
                raw,
                is_json,
                scope_name: contrib.scope_name.clone(),
                language_id: lang_id,
                extensions,
                filenames,
            });
        }

        let mut snippets = Vec::new();
        for contrib in &pkg.contributes.snippets {
            let Some(path) = resolve_ext_path(&ext_dir, &contrib.path) else {
                continue;
            };
            if let Ok(defs) = load_snippets_path(&path) {
                let lang = contrib
                    .language
                    .as_deref()
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty());
                snippets.push((lang, defs));
            }
        }

        MountedPackageAssets {
            ext_key,
            themes,
            icon_themes,
            grammars,
            lang_configs,
            ext_to_lang,
            filename_to_lang,
            snippets,
            pre_rasterized,
        }
    }

    /// Mounts pre-parsed package assets and rebuilds active derived lookup tables.
    pub fn mount(&mut self, assets: MountedPackageAssets) {
        let key = assets.ext_key.clone();
        self.mounted.insert(key.clone(), assets);
        if !self.mount_order.iter().any(|k| k == &key) {
            self.mount_order.push(key);
        }
        self.rebuild_indices();
    }

    /// Unmounts an extension by normalized `ext_key`, returning its removed assets.
    pub fn unmount(&mut self, ext_key: &str) -> Option<MountedPackageAssets> {
        let removed = self.mounted.remove(ext_key)?;
        self.mount_order.retain(|k| k != ext_key);
        if let Some(active_id) = &self.active_icon_theme_id
            && removed.icon_themes.iter().any(|t| &t.id == active_id)
        {
            self.active_icon_theme_id = None;
        }
        self.rebuild_indices();
        Some(removed)
    }

    /// Returns mounted assets for `ext_key`.
    #[must_use]
    pub fn get_mounted(&self, ext_key: &str) -> Option<&MountedPackageAssets> {
        self.mounted.get(ext_key)
    }

    /// Returns a summary of all currently active hot-reloaded extension contributions.
    #[must_use]
    pub fn summary(&self) -> HotReloadSummary {
        let theme_count = self.mounted.values().map(|a| a.themes.len()).sum();
        let icon_theme_count = self.mounted.values().map(|a| a.icon_themes.len()).sum();
        let grammar_count = self.tm_registry.loaded_scopes().len();
        let language_config_count = self.lang_configs.len();
        let snippet_count = self.snippets_by_lang.values().map(Vec::len).sum();
        HotReloadSummary {
            mounted_extensions: self.mounted.len(),
            theme_count,
            icon_theme_count,
            grammar_count,
            language_config_count,
            snippet_count,
        }
    }

    /// Finds a mounted icon theme by ID.
    #[must_use]
    pub fn find_icon_theme(&self, id: &str) -> Option<&LoadedIconTheme> {
        for key in self.mount_order.iter().rev() {
            if let Some(assets) = self.mounted.get(key)
                && let Some(theme) = assets.icon_themes.iter().find(|t| t.id == id)
            {
                return Some(theme);
            }
        }
        None
    }

    /// Resolves the lowercase extension language ID for `path` if contributed by an active `.vsix`.
    #[must_use]
    pub fn language_id_for_path(&self, path: &Path) -> Option<&str> {
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && let Some(lang) = self.filename_to_lang.get(&name.to_ascii_lowercase())
        {
            return Some(lang.as_str());
        }
        if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && let Some(lang) = self.ext_to_lang.get(&ext.to_ascii_lowercase())
        {
            return Some(lang.as_str());
        }
        None
    }

    /// Returns the active [`LanguageConfiguration`] for `path` (or built-in `lang` ID name).
    #[must_use]
    pub fn language_config_for_path(
        &self,
        path: &Path,
        fallback_lang: LanguageId,
    ) -> Option<&LanguageConfiguration> {
        if let Some(id) = self.language_id_for_path(path)
            && let Some(cfg) = self.lang_configs.get(id)
        {
            return Some(cfg);
        }
        let builtin_key = builtin_lang_key(fallback_lang);
        if !builtin_key.is_empty() {
            return self.lang_configs.get(builtin_key);
        }
        None
    }

    /// Resolves the line-comment prefix (with trailing space when absent) from active `language-configuration.json`.
    #[must_use]
    pub fn comment_prefix_for_path(&self, path: &Path, fallback_lang: LanguageId) -> Option<String> {
        let cfg = self.language_config_for_path(path, fallback_lang)?;
        let raw = cfg.comments.line_comment.as_deref()?.trim_end();
        if raw.is_empty() {
            return None;
        }
        Some(format!("{raw} "))
    }

    /// Resolves an auto-closing delimiter matching `open` for `path` from active `language-configuration.json`.
    #[must_use]
    pub fn auto_closing_pair_for_path(
        &self,
        path: &Path,
        fallback_lang: LanguageId,
        open: &str,
    ) -> Option<&str> {
        let cfg = self.language_config_for_path(path, fallback_lang)?;
        cfg.auto_closing_pairs
            .iter()
            .find(|p| p.open == open)
            .map(|p| p.close.as_str())
    }

    /// Resolves a surrounding delimiter matching `open` for `path` from active `language-configuration.json`.
    #[must_use]
    pub fn surrounding_pair_for_path(
        &self,
        path: &Path,
        fallback_lang: LanguageId,
        open: &str,
    ) -> Option<&str> {
        let cfg = self.language_config_for_path(path, fallback_lang)?;
        cfg.surrounding_pairs
            .iter()
            .find(|p| p.open == open)
            .or_else(|| cfg.auto_closing_pairs.iter().find(|p| p.open == open))
            .map(|p| p.close.as_str())
    }

    /// Returns `(scope_name, compiled_registry)` if `path` matches a mounted `syntect` grammar.
    #[must_use]
    pub fn compiled_textmate_for_path(
        &self,
        path: &Path,
    ) -> Option<(String, Arc<TextMateGrammarRegistry>)> {
        match self.tm_registry.select_track_for_path(path) {
            SyntaxEngineTrack::SyntectFancyRegex { scope_name } => self
                .tm_registry_arc
                .as_ref()
                .map(|arc| (scope_name, Arc::clone(arc))),
            SyntaxEngineTrack::TreeSitterNative => None,
        }
    }

    /// Returns all active snippet definitions matching `path` (language-scoped first, then global).
    #[must_use]
    pub fn snippets_for_path(&self, path: &Path, fallback_lang: LanguageId) -> Vec<&SnippetDefinition> {
        let mut out = Vec::new();
        if let Some(id) = self.language_id_for_path(path)
            && let Some(defs) = self.snippets_by_lang.get(id)
        {
            out.extend(defs.iter());
        } else {
            let key = builtin_lang_key(fallback_lang);
            if !key.is_empty()
                && let Some(defs) = self.snippets_by_lang.get(key)
            {
                out.extend(defs.iter());
            }
        }
        if let Some(global) = self.snippets_by_lang.get("") {
            out.extend(global.iter());
        }
        out
    }

    /// Looks up the first snippet matching `prefix` for `path`.
    #[must_use]
    pub fn find_snippet_by_prefix(
        &self,
        path: &Path,
        fallback_lang: LanguageId,
        prefix: &str,
    ) -> Option<&SnippetDefinition> {
        self.snippets_for_path(path, fallback_lang)
            .into_iter()
            .find(|def| def.prefix.iter().any(|p| p == prefix))
    }

    /// Highlights `rope` using `syntect` if `path` matches an active TextMate grammar.
    pub fn highlight_if_matched(
        &mut self,
        buffer_id: BufferId,
        version: u64,
        path: &Path,
        rope: &Rope,
    ) -> Option<Arc<SyntaxSnapshot>> {
        let track = self.tm_registry.select_track_for_path(path);
        match track {
            SyntaxEngineTrack::SyntectFancyRegex { scope_name } => self
                .tm_registry
                .highlight_rope(buffer_id, version, &scope_name, rope)
                .ok(),
            SyntaxEngineTrack::TreeSitterNative => None,
        }
    }

    /// Returns `true` when `path` currently routes to a mounted `syntect` TextMate grammar.
    #[must_use]
    pub fn matches_textmate_path(&self, path: &Path) -> bool {
        matches!(
            self.tm_registry.select_track_for_path(path),
            SyntaxEngineTrack::SyntectFancyRegex { .. }
        )
    }

    fn rebuild_indices(&mut self) {
        self.tm_registry = TextMateGrammarRegistry::new();
        self.lang_configs.clear();
        self.ext_to_lang.clear();
        self.filename_to_lang.clear();
        self.snippets_by_lang.clear();

        for key in &self.mount_order {
            let Some(assets) = self.mounted.get(key) else {
                continue;
            };
            for (lang_id, cfg) in &assets.lang_configs {
                self.lang_configs.insert(lang_id.clone(), cfg.clone());
            }
            for (ext, lang_id) in &assets.ext_to_lang {
                self.ext_to_lang.insert(ext.clone(), lang_id.clone());
            }
            for (fname, lang_id) in &assets.filename_to_lang {
                self.filename_to_lang.insert(fname.clone(), lang_id.clone());
            }
            for (lang_opt, defs) in &assets.snippets {
                let bucket_key = lang_opt.clone().unwrap_or_default();
                let bucket = self.snippets_by_lang.entry(bucket_key).or_default();
                bucket.extend(defs.iter().cloned());
            }
            for grammar in &assets.grammars {
                if grammar.is_json {
                    let _ = self.tm_registry.load_tm_language_json_with_bindings(
                        &grammar.raw,
                        &grammar.extensions,
                        &grammar.filenames,
                    );
                } else {
                    let _ = self.tm_registry.load_tm_language_xml_with_bindings(
                        &grammar.raw,
                        &grammar.extensions,
                        &grammar.filenames,
                    );
                }
                let _ = (&grammar.scope_name, &grammar.language_id);
            }
        }
        if !self.tm_registry.loaded_scopes().is_empty() {
            self.tm_registry.compile();
            self.tm_registry_arc = Some(Arc::new(self.tm_registry.clone()));
        } else {
            self.tm_registry_arc = None;
        }
    }
}

/// Resolves a manifest-relative path safely inside `ext_dir`, rejecting absolute/traversal paths.
pub(crate) fn resolve_ext_path(ext_dir: &Path, rel: &str) -> Option<PathBuf> {
    let trimmed = rel.trim().trim_start_matches("./").trim_start_matches(".\\");
    if trimmed.is_empty() {
        return None;
    }
    let rel_path = Path::new(trimmed);
    for comp in rel_path.components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    let full = ext_dir.join(rel_path);
    full.is_file().then_some(full)
}

fn normalize_theme_id(ext_key: &str, raw_id: &str) -> String {
    let slug: String = raw_id
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        format!("{ext_key}.theme")
    } else {
        format!("{ext_key}.{trimmed}")
    }
}

fn builtin_lang_key(lang: LanguageId) -> &'static str {
    match lang {
        LanguageId::Rust => "rust",
        LanguageId::TypeScript => "typescript",
        LanguageId::Tsx => "typescriptreact",
        LanguageId::JavaScript => "javascript",
        LanguageId::Json => "json",
        LanguageId::Toml => "toml",
        LanguageId::Python => "python",
        LanguageId::Css => "css",
        LanguageId::Html => "html",
        LanguageId::Markdown => "markdown",
        LanguageId::Bash => "shellscript",
        LanguageId::PlainText => "",
    }
}

fn collect_cpu_bitmap_keys(
    _dark: &VsCodeIconTheme,
    _light: &VsCodeIconTheme,
    before_len: usize,
    svg_cache: &SvgIconCache,
) -> Vec<u32> {
    let mut keys = Vec::new();
    // `SvgIconCache` allocates sequential `u32` keys starting at `1`.
    let start = u32::try_from(before_len + 1).unwrap_or(1);
    let end = u32::try_from(svg_cache.len()).unwrap_or(0);
    for key in start..=end {
        if svg_cache.get(key).is_some() {
            keys.push(key);
        }
    }
    keys
}
