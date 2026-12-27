//! Keyboard Shortcuts Editor (`TabKind::KeybindingsEditor`), `@source:` / key-lookup filter,
//! and cached virtualized row model (`DRS-321`, `ADR-0004` Decision F).

mod io;
mod labels;
pub mod record;
pub mod render;
mod wiring;

pub(crate) use io::KeybindingsIoWorker;
use labels::vscode_ui_chord_display;

use std::collections::HashSet;

use rscode_workspace::{
    CommandId, CommandRegistry, KeyChord, KeybindingSource, KeychordMachine, Platform,
};

use labels::{dump_keybindings, vscode_command_label};
use record::RecordKeysState;

/// Canonical virtual identifier stored on `TabKind::KeybindingsEditor` tabs.
pub const KEYBINDINGS_EDITOR_VIRTUAL_PATH: &str = "rscode://keybindings";

/// Parsed search filter supporting `@source:user|system|extension`, quoted key-lookup (`"cmd+k"`),
/// and case-insensitive free-text tokens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedKeybindingFilter {
    /// Optional source layer filter (`@source:user`, `@source:system`, `@source:extension`).
    pub source: Option<KeybindingSource>,
    /// Optional quoted key chord lookup (e.g. `"cmd+k"` or `"ctrl+b"`).
    pub key_lookup: Option<String>,
    /// Free-text lowercase tokens matched against title, category, command ID, key, and `when`.
    pub terms: Vec<String>,
}

impl ParsedKeybindingFilter {
    /// Parses a Keyboard Shortcuts search query.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let mut out = Self::default();
        let mut chars = raw.chars().peekable();
        while let Some(&ch) = chars.peek() {
            if ch.is_whitespace() {
                chars.next();
                continue;
            }
            if ch == '"' {
                chars.next();
                let mut quoted = String::new();
                for qch in chars.by_ref() {
                    if qch == '"' {
                        break;
                    }
                    quoted.push(qch);
                }
                let q = quoted.trim().to_ascii_lowercase();
                if !q.is_empty() {
                    out.key_lookup = Some(q);
                }
                continue;
            }
            let mut tok = String::new();
            while let Some(&tch) = chars.peek() {
                if tch.is_whitespace() {
                    break;
                }
                tok.push(tch);
                chars.next();
            }
            let lower = tok.to_ascii_lowercase();
            if let Some(rest) = lower.strip_prefix("@source:") {
                out.source = match rest {
                    "user" => Some(KeybindingSource::User),
                    "system" | "default" => Some(KeybindingSource::System),
                    "extension" | "ext" => Some(KeybindingSource::Extension),
                    _ => out.source,
                };
            } else if !lower.is_empty() {
                out.terms.push(lower);
            }
        }
        out
    }
}

/// Cached display row rendered in the virtualized Keyboard Shortcuts table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeybindingRow {
    /// Dispatched command ID.
    pub command: CommandId,
    /// Human-readable `"Category: Title"` label.
    pub title: String,
    /// Bound chord (`None` for unbound registered commands).
    pub chord: Option<KeyChord>,
    /// Pre-formatted platform symbol string for `ui.kbd`.
    pub key_display: String,
    /// Pre-formatted lowercase JSONC spec for key-lookup filtering (e.g. `"cmd+k cmd+s"`).
    pub key_spec: String,
    /// Lowercase ASCII display string (e.g. `"cmd+k cmd+s"` / `"ctrl+b"`) for key-lookup matching.
    pub key_vscode_lower: String,
    /// Raw `when` context clause.
    pub raw_when: String,
    /// Layer provenance (`System`, `Extension`, or `User`).
    pub source: KeybindingSource,
}

/// Inline `Change When Expression` draft state.
#[derive(Clone, Debug)]
pub struct EditWhenState {
    /// Target command ID.
    pub command: CommandId,
    /// Human-readable command label (zero raw `CommandId` leak in UI).
    pub command_label: String,
    /// Target bound chord.
    pub key_chord: KeyChord,
    /// Editable `when` clause draft.
    pub draft: String,
}

/// Actions emitted by [`render::render_keybindings_editor`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeybindingsEditorAction {
    /// No user action this frame.
    None,
    /// Begin Record Keys mode for `(command, existing_chord)`.
    StartRecord(CommandId, Option<KeyChord>),
    /// Persist a recorded key chord via lossless CST writeback.
    CommitBinding {
        /// Command being rebound.
        command: CommandId,
        /// Optional prior chord being replaced.
        previous_chord: Option<KeyChord>,
        /// Newly captured chord.
        new_chord: KeyChord,
        /// Optional `when` expression preserved.
        when: Option<String>,
    },
    /// Remove a binding (`"-command"` CST tombstone when suppressing System/Extension layers).
    RemoveBinding {
        /// Command to unbind.
        command: CommandId,
        /// Bound chord to remove.
        chord: KeyChord,
        /// Active provenance layer.
        source: KeybindingSource,
    },
    /// Remove all user overrides and tombstones for `command`.
    ResetBinding {
        /// Command to reset.
        command: CommandId,
    },
    /// Open inline `Change When Expression` editor for `(command, chord)`.
    StartEditWhen {
        /// Target command ID.
        command: CommandId,
        /// Bound chord.
        chord: KeyChord,
        /// Current `when` text.
        current_when: String,
    },
    /// Commit updated `when` expression via lossless CST writeback.
    CommitWhen {
        /// Target command ID.
        command: CommandId,
        /// Bound chord.
        key_chord: KeyChord,
        /// Updated `when` text (empty clears `"when"`).
        new_when: String,
    },
    /// Copy raw command ID to clipboard mirror.
    CopyCommandId(CommandId),
    /// Open `keybindings.json` in a text editor tab.
    OpenKeybindingsJson,
}

/// Persistent UI & cache state for `TabKind::KeybindingsEditor`.
pub struct KeybindingsEditorState {
    /// Search bar query string.
    pub query: String,
    /// Whether the search bar owns keyboard focus.
    pub search_focused: bool,
    /// One-shot autofocus request for the search bar.
    pub focus_search_pending: bool,
    /// Whether `Sort by Precedence` ordering (`User -> Extension -> System`) is enabled.
    pub sort_by_precedence: bool,
    /// Whether the search bar's inline `Record Keys` filter mode is active.
    pub record_filter_active: bool,
    /// Last rendered bounding rect of the centered `Define Keybinding` modal card (when open).
    pub last_record_modal_rect: Option<cpui::Rect>,
    /// Currently highlighted row index.
    pub selected_row: usize,
    /// Whether a table row selection is visually active (false until click or keyboard nav).
    pub has_selection: bool,
    /// Virtualized vertical scroll offset in logical pixels.
    pub scroll_y: f32,
    /// Last measured viewport height for virtualization math.
    pub last_viewport_h: f32,
    /// Active Record Keys state (`Some` when capturing a chord).
    pub recording: Option<RecordKeysState>,
    /// Active inline `Change When Expression` editor (`Some` when editing).
    pub editing_when: Option<EditWhenState>,
    /// Transient status or error banner `(is_error, message)`.
    pub status_banner: Option<(bool, String)>,
    /// Cached filtered rows (rebuilt only on dirty/query/keymap revision change).
    pub rows: Vec<KeybindingRow>,
    /// Parsed filter matching `synced_query`.
    pub parsed_filter: ParsedKeybindingFilter,
    /// Whether the floating VS Code `1.151.1` Keyboard Shortcuts modal is open.
    pub modal_open: bool,
    /// Whether the floating Keyboard Shortcuts modal is maximized.
    pub modal_maximized: bool,
    /// Local dirty flag forcing rebuild on next frame.
    pub dirty: bool,
    /// Prefix-jump `TypeNavigation` buffer (`800ms` reset) when search bar is unfocused.
    pub type_nav: crate::explorer::filter::TypeNavState,
    synced_query: String,
    synced_keymap_revision: u64,
    synced_sort_by_precedence: bool,
}

impl Default for KeybindingsEditorState {
    fn default() -> Self {
        Self::new()
    }
}

impl KeybindingsEditorState {
    /// Creates an empty, un-synced `KeybindingsEditorState`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            query: String::new(),
            search_focused: false,
            focus_search_pending: false,
            sort_by_precedence: false,
            record_filter_active: false,
            last_record_modal_rect: None,
            selected_row: 0,
            has_selection: false,
            scroll_y: 0.0,
            last_viewport_h: 400.0,
            recording: None,
            editing_when: None,
            status_banner: None,
            rows: Vec::new(),
            parsed_filter: ParsedKeybindingFilter::default(),
            modal_open: false,
            modal_maximized: false,
            dirty: true,
            type_nav: crate::explorer::filter::TypeNavState::new(),
            synced_query: String::new(),
            synced_keymap_revision: 0,
            synced_sort_by_precedence: false,
        }
    }

    /// Marks the cached table stale so the next sync rebuilds it.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Rebuilds `self.rows` only when dirty, query changed, sort changed, or keymap revision bumped (zero alloc when idle).
    pub fn ensure_synced(
        &mut self,
        keymap: &KeychordMachine,
        registry: &CommandRegistry,
        keymap_revision: u64,
    ) {
        if !self.dirty
            && self.synced_keymap_revision == keymap_revision
            && self.synced_query == self.query
            && self.synced_sort_by_precedence == self.sort_by_precedence
        {
            return;
        }
        self.parsed_filter = ParsedKeybindingFilter::parse(&self.query);
        self.rows = build_filtered_rows(
            keymap,
            registry,
            &self.parsed_filter,
            self.sort_by_precedence,
        );
        if self.selected_row >= self.rows.len() {
            self.selected_row = self.rows.len().saturating_sub(1);
        }
        self.dirty = false;
        self.synced_keymap_revision = keymap_revision;
        self.synced_query.clone_from(&self.query);
        self.synced_sort_by_precedence = self.sort_by_precedence;
    }
}

fn build_filtered_rows(
    keymap: &KeychordMachine,
    registry: &CommandRegistry,
    filter: &ParsedKeybindingFilter,
    sort_by_precedence: bool,
) -> Vec<KeybindingRow> {
    let platform = keymap.platform();
    let mut rows = Vec::new();
    let mut seen_cmds: HashSet<&str> = HashSet::new();

    for rule in keymap.rules().iter().rev() {
        seen_cmds.insert(rule.command.0);
        let title = vscode_command_label(rule.command.0).to_owned();
        let row = KeybindingRow {
            command: rule.command,
            title,
            chord: Some(rule.chord),
            key_display: vscode_ui_chord_display(rule.chord, platform),
            key_spec: rule.chord.to_jsonc_spec(),
            key_vscode_lower: rule.chord.display_for_platform(platform).to_ascii_lowercase(),
            raw_when: rule.raw_when.clone(),
            source: rule.source,
        };
        if row_matches_filter(&row, filter) {
            rows.push(row);
        }
    }

    for desc in registry.all() {
        if seen_cmds.contains(desc.id.0) {
            continue;
        }
        seen_cmds.insert(desc.id.0);
        let row = KeybindingRow {
            command: desc.id,
            title: vscode_command_label(desc.id.0).to_owned(),
            chord: None,
            key_display: String::new(),
            key_spec: String::new(),
            key_vscode_lower: String::new(),
            raw_when: String::new(),
            source: KeybindingSource::System,
        };
        if row_matches_filter(&row, filter) {
            rows.push(row);
        }
    }

    // Append validated entries from `specs/vscode-1.151.1-ref/ref-commands-and-keys.json`
    // (100% `View: Toggle *` + core workbench commands; whitespace IDs already filtered out).
    for entry in crate::quick_input::ref_command_catalog().entries() {
        let id_str: &'static str = entry.id.as_str();
        if !seen_cmds.insert(id_str) {
            continue;
        }
        let chord = entry
            .key_for_platform(platform)
            .and_then(|spec| KeyChord::parse_for_platform(spec, platform).ok());
        let (key_display, key_spec, key_vscode_lower) = match chord {
            Some(c) => (
                vscode_ui_chord_display(c, platform),
                c.to_jsonc_spec(),
                c.display_for_platform(platform).to_ascii_lowercase(),
            ),
            None => (String::new(), String::new(), String::new()),
        };
        let row = KeybindingRow {
            command: CommandId(id_str),
            title: vscode_command_label(id_str).to_owned(),
            chord,
            key_display,
            key_spec,
            key_vscode_lower,
            raw_when: entry.when.clone().unwrap_or_default(),
            source: KeybindingSource::System,
        };
        if row_matches_filter(&row, filter) {
            rows.push(row);
        }
    }

    // Catalog skips dump rows with `title: null`. Keyboard Shortcuts still lists those
    // commands; `getCommandLabel` fills MenuRegistry / Command Palette / editor-action text.
    for entry in dump_keybindings() {
        if !seen_cmds.insert(entry.id) {
            continue;
        }
        let chord = entry
            .key_for_platform(platform)
            .and_then(|spec| KeyChord::parse_for_platform(spec, platform).ok());
        let (key_display, key_spec, key_vscode_lower) = match chord {
            Some(c) => (
                vscode_ui_chord_display(c, platform),
                c.to_jsonc_spec(),
                c.display_for_platform(platform).to_ascii_lowercase(),
            ),
            None => (String::new(), String::new(), String::new()),
        };
        let row = KeybindingRow {
            command: CommandId(entry.id),
            title: vscode_command_label(entry.id).to_owned(),
            chord,
            key_display,
            key_spec,
            key_vscode_lower,
            raw_when: entry.when.clone(),
            source: KeybindingSource::System,
        };
        if row_matches_filter(&row, filter) {
            rows.push(row);
        }
    }

    expand_inline_suggest_defaults(&mut rows, platform, filter);
    if sort_by_precedence {
        rows.sort_by_key(|row| {
            let src_rank = match row.source {
                KeybindingSource::User => 0u8,
                KeybindingSource::Extension => 1u8,
                KeybindingSource::System => 2u8,
            };
            (src_rank, row.chord.is_none())
        });
    } else {
        // keybindingsEditorModel.ts compareKeybindingData: assigned first, then labeled
        // commands by `commandLabel.localeCompare`, unlabeled commands last.
        rows.sort_by(|a, b| {
            a.chord.is_none()
                .cmp(&b.chord.is_none())
                .then_with(|| a.title.is_empty().cmp(&b.title.is_empty()))
                .then_with(|| a.title.to_ascii_lowercase().cmp(&b.title.to_ascii_lowercase()))
                .then_with(|| a.command.0.cmp(b.command.0))
        });
    }

    rows
}

/// Extra default rows from `inlineCompletions/browser/controller/commands.ts`.
/// `commands.ts` registers a second Tab / Shift+Tab rule for `inInlineEditsPreviewEditor`.
fn expand_inline_suggest_defaults(
    rows: &mut Vec<KeybindingRow>,
    platform: Platform,
    filter: &ParsedKeybindingFilter,
) {
    const COMMIT_WHEN: &str = "inlineEditIsVisible && tabShouldAcceptInlineEdit && !editorHoverFocused && !editorTabMovesFocus && !suggestWidgetVisible || inlineEditIsVisible && inlineSuggestionVisible && tabShouldAcceptInlineEdit && !editorHoverFocused && !editorTabMovesFocus && !suggestWidgetVisible || inlineSuggestionHasIndentationLessThanTabSize && inlineSuggestionVisible && !editor.hasSelection && !editorHoverFocused && !editorTabMovesFocus && !suggestWidgetVisible || inlineEditIsVisible && inlineSuggestionHasIndentationLessThanTabSize && inlineSuggestionVisible && !editor.hasSelection && !editorHoverFocused && !editorTabMovesFocus && !suggestWidgetVisible";
    const PREVIEW_WHEN: &str = "inInlineEditsPreviewEditor";
    const ALT_WHEN: &str = "inlineEditIsVisible && inlineSuggestionAlternativeActionVisible";
    replace_system_defaults(
        rows,
        platform,
        filter,
        InlineSuggestDefault {
            command: "editor.action.inlineSuggest.commit",
            title: "Accept Inline Suggestion",
            key: "tab",
            primary_when: COMMIT_WHEN,
            extra_when: PREVIEW_WHEN,
        },
    );
    replace_system_defaults(
        rows,
        platform,
        filter,
        InlineSuggestDefault {
            command: "editor.action.inlineSuggest.commitAlternativeAction",
            title: "Accept Inline Suggestion Alternative Action",
            key: "shift+tab",
            primary_when: PREVIEW_WHEN,
            extra_when: ALT_WHEN,
        },
    );
}

struct InlineSuggestDefault {
    command: &'static str,
    title: &'static str,
    key: &'static str,
    primary_when: &'static str,
    extra_when: &'static str,
}

fn replace_system_defaults(
    rows: &mut Vec<KeybindingRow>,
    platform: Platform,
    filter: &ParsedKeybindingFilter,
    spec: InlineSuggestDefault,
) {
    let Ok(chord) = KeyChord::parse_for_platform(spec.key, platform) else {
        return;
    };
    rows.retain(|row| !(row.command.0 == spec.command && row.source == KeybindingSource::System));
    for when in [spec.primary_when, spec.extra_when] {
        let row = default_kb_row(spec.command, spec.title, chord, platform, when);
        if row_matches_filter(&row, filter) {
            rows.push(row);
        }
    }
}

fn default_kb_row(
    command: &'static str,
    title: &str,
    chord: KeyChord,
    platform: Platform,
    when: &str,
) -> KeybindingRow {
    KeybindingRow {
        command: CommandId(command),
        title: title.to_owned(),
        chord: Some(chord),
        key_display: vscode_ui_chord_display(chord, platform),
        key_spec: chord.to_jsonc_spec(),
        key_vscode_lower: chord.display_for_platform(platform).to_ascii_lowercase(),
        raw_when: when.to_owned(),
        source: KeybindingSource::System,
    }
}

fn row_matches_filter(row: &KeybindingRow, filter: &ParsedKeybindingFilter) -> bool {
    if let Some(src) = filter.source
        && row.source != src
    {
        return false;
    }
    if let Some(ref key_q) = filter.key_lookup {
        let disp_lower = row.key_display.to_ascii_lowercase();
        let matched = !row.key_spec.is_empty()
            && (row.key_spec.contains(key_q.as_str())
                || row.key_vscode_lower.contains(key_q.as_str())
                || disp_lower.contains(key_q.as_str()));
        if !matched {
            return false;
        }
    }
    for term in &filter.terms {
        let hit = row.title.to_ascii_lowercase().contains(term.as_str())
            || row.command.0.to_ascii_lowercase().contains(term.as_str())
            || row.raw_when.to_ascii_lowercase().contains(term.as_str())
            || row.key_spec.contains(term.as_str())
            || row.key_vscode_lower.contains(term.as_str())
            || row.source.label().to_ascii_lowercase().contains(term.as_str());
        if !hit {
            return false;
        }
    }
    true
}
