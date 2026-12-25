//! Immutable zero-allocation [`NlsCatalog`] with pre-stripped mnemonics and contiguous storage.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};

use serde::Deserialize;

use super::locale::DEFAULT_LOCALE;

/// Compile-time descriptor identifying a single localizable UI string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NlsKey {
    /// Upstream `Code - OSS` module path (e.g. `"vs/editor/browser/editorExtensions"`).
    pub module: &'static str,
    /// Localization key within `module` (e.g. `"miUndo"`).
    pub key: &'static str,
    /// Plain English fallback returned in `O(1)` when no translation is loaded.
    pub default_en: &'static str,
}

impl NlsKey {
    /// Creates a new compile-time [`NlsKey`].
    #[must_use]
    pub const fn new(
        module: &'static str,
        key: &'static str,
        default_en: &'static str,
    ) -> Self {
        Self {
            module,
            key,
            default_en,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct StoredEntry {
    plain_start: usize,
    plain_len: usize,
    mnemonic: Option<char>,
}

/// Immutable, `Send + Sync` localization catalog designed for zero-allocation `ui()` borrows.
///
/// All `&&X` mnemonic markers are parsed once at load time and plain labels are packed into a
/// single contiguous [`Box<str>`] arena. Steady-frame lookups borrow `&str` in `O(1)` with zero
/// heap allocations.
#[derive(Clone, Debug)]
pub struct NlsCatalog {
    locale: Box<str>,
    arena: Box<str>,
    entries: HashMap<Box<str>, HashMap<Box<str>, StoredEntry>>,
    entry_count: usize,
}

impl Default for NlsCatalog {
    fn default() -> Self {
        Self::english()
    }
}

#[derive(Debug, Deserialize)]
struct RawMainI18n {
    #[serde(default)]
    contents: BTreeMap<String, BTreeMap<String, String>>,
}

impl NlsCatalog {
    /// Creates an empty English fallback catalog (`O(1)` return of `key.default_en`).
    #[must_use]
    pub fn english() -> Self {
        Self {
            locale: Box::from(DEFAULT_LOCALE),
            arena: Box::from(""),
            entries: HashMap::new(),
            entry_count: 0,
        }
    }

    /// Returns a shared singleton [`Arc<NlsCatalog>`] for the English fallback catalog.
    #[must_use]
    pub fn english_arc() -> Arc<Self> {
        static ENGLISH: OnceLock<Arc<NlsCatalog>> = OnceLock::new();
        Arc::clone(ENGLISH.get_or_init(|| Arc::new(Self::english())))
    }

    /// Builds an [`NlsCatalog`] directly from a `main.i18n.json` JSON string.
    pub fn from_main_i18n_json(
        locale: impl Into<String>,
        json: &str,
    ) -> Result<Self, serde_json::Error> {
        let parsed: RawMainI18n = serde_json::from_str(json)?;
        Ok(Self::from_contents(locale, parsed.contents))
    }

    /// Builds an [`NlsCatalog`] from a nested `(module_path -> (nls_key -> localized_string))` map.
    #[must_use]
    pub fn from_contents<I, J, M, K, V>(locale: impl Into<String>, contents: I) -> Self
    where
        I: IntoIterator<Item = (M, J)>,
        J: IntoIterator<Item = (K, V)>,
        M: Into<String>,
        K: Into<String>,
        V: AsRef<str>,
    {
        let mut builder = NlsCatalogBuilder::new(locale);
        builder.extend_contents(contents);
        builder.build()
    }

    /// Returns the normalized locale tag represented by this catalog.
    #[must_use]
    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// Returns the number of localized `(module, key)` entries loaded into this catalog.
    #[must_use]
    pub const fn entry_count(&self) -> usize {
        self.entry_count
    }

    /// Returns `true` when this catalog contains no translation entries.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entry_count == 0
    }

    /// Returns `true` when `(module, key)` is present in this catalog.
    #[must_use]
    pub fn contains(&self, module: &str, key: &str) -> bool {
        self.entries
            .get(module)
            .is_some_and(|table| table.contains_key(key))
    }

    /// Looks up the pre-stripped plain label for `key` (zero heap allocations, `O(1)` fallback
    /// to `key.default_en`).
    #[must_use]
    pub fn lookup_plain(&self, key: NlsKey) -> &str {
        match self.entries.get(key.module).and_then(|m| m.get(key.key)) {
            Some(entry) => self.slice(*entry),
            None => key.default_en,
        }
    }

    /// Looks up the pre-stripped label and optional mnemonic character for `key` (zero heap
    /// allocations, `O(1)` fallback to `key.default_en`).
    #[must_use]
    pub fn lookup_mnemonic(&self, key: NlsKey) -> (&str, Option<char>) {
        match self.entries.get(key.module).and_then(|m| m.get(key.key)) {
            Some(entry) => (self.slice(*entry), entry.mnemonic),
            None => (key.default_en, find_mnemonic(key.default_en)),
        }
    }

    /// Formats a localized string by replacing `{0}`, `{1}`, ... positional placeholders.
    ///
    /// Intended for off-frame or event-time formatting rather than hot steady frames.
    #[must_use]
    pub fn format_args(&self, key: NlsKey, args: &[&str]) -> String {
        format_template(self.lookup_plain(key), args)
    }

    fn slice(&self, entry: StoredEntry) -> &str {
        let end = entry.plain_start + entry.plain_len;
        &self.arena[entry.plain_start..end]
    }
}

/// Incremental builder for assembling an immutable [`NlsCatalog`] off-thread.
#[derive(Debug)]
pub struct NlsCatalogBuilder {
    locale: String,
    arena: String,
    entries: HashMap<Box<str>, HashMap<Box<str>, StoredEntry>>,
    entry_count: usize,
}

impl NlsCatalogBuilder {
    /// Creates a new empty builder for `locale`.
    #[must_use]
    pub fn new(locale: impl Into<String>) -> Self {
        Self {
            locale: locale.into(),
            arena: String::new(),
            entries: HashMap::new(),
            entry_count: 0,
        }
    }

    /// Inserts or overwrites a single `(module, key) -> value` entry, pre-stripping any `&&`
    /// mnemonic marker into the contiguous arena.
    pub fn insert(&mut self, module: impl Into<String>, key: impl Into<String>, value: &str) {
        let (plain, mnemonic) = parse_mnemonic(value);
        let plain_start = self.arena.len();
        self.arena.push_str(&plain);
        let stored = StoredEntry {
            plain_start,
            plain_len: plain.len(),
            mnemonic,
        };
        let table = self
            .entries
            .entry(module.into().into_boxed_str())
            .or_default();
        if table.insert(key.into().into_boxed_str(), stored).is_none() {
            self.entry_count += 1;
        }
    }

    /// Extends the builder from any nested `(module -> (key -> value))` collection.
    pub fn extend_contents<I, J, M, K, V>(&mut self, contents: I)
    where
        I: IntoIterator<Item = (M, J)>,
        J: IntoIterator<Item = (K, V)>,
        M: Into<String>,
        K: Into<String>,
        V: AsRef<str>,
    {
        for (module, kv) in contents {
            let mod_key: Box<str> = module.into().into_boxed_str();
            let table = self.entries.entry(mod_key).or_default();
            for (key, value) in kv {
                let (plain, mnemonic) = parse_mnemonic(value.as_ref());
                let plain_start = self.arena.len();
                self.arena.push_str(&plain);
                let stored = StoredEntry {
                    plain_start,
                    plain_len: plain.len(),
                    mnemonic,
                };
                if table.insert(key.into().into_boxed_str(), stored).is_none() {
                    self.entry_count += 1;
                }
            }
        }
    }

    /// Freezes the builder into an immutable [`NlsCatalog`].
    #[must_use]
    pub fn build(self) -> NlsCatalog {
        let mut arena = self.arena;
        arena.shrink_to_fit();
        NlsCatalog {
            locale: self.locale.into_boxed_str(),
            arena: arena.into_boxed_str(),
            entries: self.entries,
            entry_count: self.entry_count,
        }
    }
}

/// Strips VS Code `&&X` mnemonic markers (including CJK parenthetical `(&&X)` / `（&&X）`, even
/// before trailing `...` or `…`) and returns `(plain_text, first_mnemonic_char)`.
///
/// Only `&&` immediately followed by a Unicode alphanumeric character (covering ASCII letters,
/// digits, and CJK characters like `&&卸载`) is treated as a mnemonic prefix. Literal code tokens
/// such as `foo && bar` or `&& 或 ||` are preserved verbatim.
#[must_use]
pub fn parse_mnemonic(input: &str) -> (String, Option<char>) {
    if !input.contains("&&") {
        return (input.to_owned(), None);
    }
    let mut out = String::with_capacity(input.len());
    let mut mnemonic = None;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        // Match VS Code CJK parenthetical mnemonics like `文件(&&F)`, `打开(&&O)...`,
        // `命令面板(&&C)…`, or fullwidth `文件（&&F）` and omit the whole `(&&X)` wrapper
        // from plain labels while still capturing `X` as the mnemonic key.
        if (ch == '(' || ch == '（')
            && let Some((m, rest)) = consume_paren_mnemonic(ch, chars.clone())
        {
            if mnemonic.is_none() {
                mnemonic = Some(m.to_ascii_uppercase());
            }
            chars = rest;
            continue;
        }
        if ch == '&' && chars.peek() == Some(&'&') {
            let mut look = chars.clone();
            let _ = look.next(); // consume second '&'
            if let Some(&target) = look.peek()
                && target.is_alphanumeric()
            {
                let _ = chars.next(); // consume second '&'
                if let Some(m) = chars.next() {
                    if mnemonic.is_none() {
                        mnemonic = Some(m.to_ascii_uppercase());
                    }
                    out.push(m);
                }
                continue;
            }
        }
        out.push(ch);
    }

    (out, mnemonic)
}

fn consume_paren_mnemonic(
    open: char,
    mut it: std::iter::Peekable<std::str::Chars<'_>>,
) -> Option<(char, std::iter::Peekable<std::str::Chars<'_>>)> {
    let expected_close = if open == '（' { '）' } else { ')' };
    if it.next() != Some('&') || it.next() != Some('&') {
        return None;
    }
    let target = it.next()?;
    if !target.is_ascii_alphanumeric() {
        return None;
    }
    if it.next() != Some(expected_close) {
        return None;
    }
    Some((target, it))
}

fn find_mnemonic(input: &str) -> Option<char> {
    if !input.contains("&&") {
        return None;
    }
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' && chars.peek() == Some(&'&') {
            let mut look = chars.clone();
            let _ = look.next();
            if let Some(&target) = look.peek()
                && target.is_alphanumeric()
            {
                return Some(target.to_ascii_uppercase());
            }
        }
    }
    None
}

/// Replaces `{0}`, `{1}`, ... positional placeholders in a single pass without re-scanning
/// substituted argument values. Out-of-bounds indices and non-numeric braces remain verbatim.
#[must_use]
pub fn format_template(template: &str, args: &[&str]) -> String {
    if args.is_empty() || !template.contains('{') {
        return template.to_owned();
    }
    let mut out = String::with_capacity(template.len());
    let mut cursor = 0;

    while cursor < template.len() {
        let Some(rel_open) = template[cursor..].find('{') else {
            out.push_str(&template[cursor..]);
            break;
        };
        let open = cursor + rel_open;
        out.push_str(&template[cursor..open]);

        let after_open = open + 1;
        let Some(rel_close) = template[after_open..].find('}') else {
            out.push_str(&template[open..]);
            break;
        };
        let close = after_open + rel_close;
        let index_str = &template[after_open..close];

        if !index_str.is_empty()
            && index_str.bytes().all(|b| b.is_ascii_digit())
            && let Ok(idx) = index_str.parse::<usize>()
            && let Some(arg) = args.get(idx)
        {
            out.push_str(arg);
            cursor = close + 1;
        } else {
            out.push('{');
            cursor = after_open;
        }
    }

    out
}
