//! Active UI focus/visibility bitflags (`WhenContext`) and boolean `when` clause evaluator
//! with exact overlap analysis for Keyboard Shortcuts conflict detection.

use bitflags::bitflags;

use super::types::KeymapError;

bitflags! {
    /// Active UI focus and visibility flags evaluated by VS Code `when` clauses.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct WhenContext: u32 {
        /// `editorTextFocus`
        const EDITOR_FOCUS               = 1 << 0;
        /// `terminalFocus`
        const TERMINAL_FOCUS             = 1 << 1;
        /// `explorerFocus` / `filesExplorerFocus`
        const EXPLORER_FOCUS             = 1 << 2;
        /// `inQuickOpen`
        const QUICK_INPUT_OPEN           = 1 << 3;
        /// `findWidgetVisible`
        const FIND_WIDGET_OPEN           = 1 << 4;
        /// `sideBarVisible`
        const SIDEBAR_VISIBLE            = 1 << 5;
        /// `panelVisible`
        const PANEL_VISIBLE              = 1 << 6;
        /// `hasMultiCursor`
        const HAS_MULTI_CURSOR           = 1 << 7;
        /// `suggestWidgetVisible` (V1.1 M4)
        const COMPLETION_OPEN            = 1 << 8;
        /// `inDiffEditor` (V1.2 M5)
        const DIFF_EDITOR_FOCUS          = 1 << 9;
        /// `codeActionMenuVisible` (V1.3 M6)
        const CODE_ACTION_OPEN           = 1 << 10;
        /// `inDebugMode` (V1.5 M8)
        const DEBUG_IN_PROGRESS          = 1 << 11;
        /// `editorHasSelection` (V2.1 M10)
        const EDITOR_HAS_SELECTION       = 1 << 12;
        /// `editorReadonly` (V2.5 M14)
        const EDITOR_READONLY            = 1 << 13;
        /// `searchViewletVisible` (V2.5 M14)
        const SEARCH_VIEWLET_VISIBLE     = 1 << 14;
        /// `auxiliaryBarVisible` (V2.5 M14)
        const AUXILIARY_BAR_VISIBLE      = 1 << 15;
        /// `terminalProcessSupported` (V2.5 M14)
        const TERMINAL_PROCESS_SUPPORTED = 1 << 16;
        /// `inSettingsEditor` (V2.5 M14)
        const IN_SETTINGS_EDITOR         = 1 << 17;
        /// `inKeybindingsEditor` (V2.5 M14)
        const IN_KEYBINDINGS_EDITOR      = 1 << 18;
        /// `activeEditorIsPinned` (sticky tab)
        const ACTIVE_EDITOR_IS_PINNED    = 1 << 19;
        /// A terminal in an editor group owns keyboard focus.
        const TERMINAL_EDITOR_FOCUS      = 1 << 20;
        /// `enableFrozenViews` (rscode experimental UI setting).
        const FROZEN_VIEWS_ENABLED       = 1 << 21;
    }
}

impl WhenContext {
    /// Resolves a VS Code `when` variable name to its corresponding flag constant.
    #[must_use]
    pub fn from_ident(ident: &str) -> Option<Self> {
        let flag = match ident {
            "editorTextFocus" | "editorFocus" => Self::EDITOR_FOCUS,
            "terminalFocus" => Self::TERMINAL_FOCUS,
            "terminalEditorFocus" => Self::TERMINAL_EDITOR_FOCUS,
            "explorerFocus" | "filesExplorerFocus" => Self::EXPLORER_FOCUS,
            "inQuickOpen" => Self::QUICK_INPUT_OPEN,
            "findWidgetVisible" => Self::FIND_WIDGET_OPEN,
            "sideBarVisible" => Self::SIDEBAR_VISIBLE,
            "panelVisible" => Self::PANEL_VISIBLE,
            "hasMultiCursor" => Self::HAS_MULTI_CURSOR,
            "suggestWidgetVisible" => Self::COMPLETION_OPEN,
            "inDiffEditor" => Self::DIFF_EDITOR_FOCUS,
            "codeActionMenuVisible" => Self::CODE_ACTION_OPEN,
            "inDebugMode" => Self::DEBUG_IN_PROGRESS,
            "editorHasSelection" => Self::EDITOR_HAS_SELECTION,
            "editorReadonly" => Self::EDITOR_READONLY,
            "searchViewletVisible" => Self::SEARCH_VIEWLET_VISIBLE,
            "auxiliaryBarVisible" => Self::AUXILIARY_BAR_VISIBLE,
            "terminalProcessSupported" => Self::TERMINAL_PROCESS_SUPPORTED,
            "inSettingsEditor" => Self::IN_SETTINGS_EDITOR,
            "inKeybindingsEditor" => Self::IN_KEYBINDINGS_EDITOR,
            "activeEditorIsPinned" => Self::ACTIVE_EDITOR_IS_PINNED,
            "enableFrozenViews" | "workbench.experimental.enableFrozenViews" => Self::FROZEN_VIEWS_ENABLED,
            _ => return None,
        };
        Some(flag)
    }

    /// Looks up a single named VS Code `when` variable against active flags.
    #[must_use]
    pub fn flag_by_name(self, ident: &str) -> Option<bool> {
        match ident {
            "true" => Some(true),
            "false" => Some(false),
            other => Self::from_ident(other).map(|flag| self.contains(flag)),
        }
    }
}

/// Parsed boolean `when` predicate (`!`, `&&`, `||`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhenExpr {
    /// Unconditional binding.
    Always,
    /// Single context flag check.
    Var(WhenContext),
    /// Logical negation (`!expr`).
    Not(Box<Self>),
    /// Logical conjunction (`a && b`).
    And(Vec<Self>),
    /// Logical disjunction (`a || b`).
    Or(Vec<Self>),
}

impl WhenExpr {
    /// Parses a VS Code boolean `when` expression such as `"editorTextFocus && !inQuickOpen"`.
    pub fn parse(raw: &str) -> Result<Self, KeymapError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == "true" {
            return Ok(Self::Always);
        }
        let or_parts: Vec<&str> = trimmed.split("||").collect();
        if or_parts.len() > 1 {
            let mut branches = Vec::with_capacity(or_parts.len());
            for part in or_parts {
                branches.push(Self::parse_and(part)?);
            }
            return Ok(Self::Or(branches));
        }
        Self::parse_and(trimmed)
    }

    fn parse_and(raw: &str) -> Result<Self, KeymapError> {
        let and_parts: Vec<&str> = raw.split("&&").collect();
        if and_parts.len() > 1 {
            let mut terms = Vec::with_capacity(and_parts.len());
            for part in and_parts {
                terms.push(Self::parse_atom(part)?);
            }
            return Ok(Self::And(terms));
        }
        Self::parse_atom(raw)
    }

    fn parse_atom(raw: &str) -> Result<Self, KeymapError> {
        let s = raw.trim();
        if let Some(rest) = s.strip_prefix('!') {
            return Ok(Self::Not(Box::new(Self::parse_atom(rest)?)));
        }
        match s {
            "true" => Ok(Self::Always),
            "false" => Ok(Self::Not(Box::new(Self::Always))),
            other => WhenContext::from_ident(other)
                .map(Self::Var)
                .ok_or_else(|| KeymapError::UnknownWhenVariable(other.to_owned())),
        }
    }

    /// Evaluates this predicate against `ctx`.
    #[must_use]
    pub fn matches(&self, ctx: WhenContext) -> bool {
        match self {
            Self::Always => true,
            Self::Var(flag) => ctx.contains(*flag),
            Self::Not(inner) => !inner.matches(ctx),
            Self::And(items) => items.iter().all(|e| e.matches(ctx)),
            Self::Or(items) => items.iter().any(|e| e.matches(ctx)),
        }
    }

    /// keybindingResolver.ts:91. A removal covers a default if its condition is implied
    /// by that default. Preserve unrelated contexts when an expression is unsupported.
    #[must_use]
    pub fn removal_matches(default: &str, removal: &str) -> bool {
        let (default, removal) = (default.trim(), removal.trim());
        if matches!(removal, "" | "true") || removal == default {
            return true;
        }
        let (Ok(rule), Ok(removed)) = (Self::parse(default), Self::parse(removal)) else {
            return false;
        };
        !rule.may_overlap(&Self::Not(Box::new(removed)))
    }

    /// Returns `true` if `self` and `other` can simultaneously evaluate to `true` for at least
    /// one combination of context flags (exact SAT check for up to 12 variables; conservative
    /// `true` beyond that).
    #[must_use]
    pub fn may_overlap(&self, other: &Self) -> bool {
        if self == other {
            return !matches!(self, Self::Not(inner) if matches!(inner.as_ref(), Self::Always));
        }
        if matches!(self, Self::Always) || matches!(other, Self::Always) {
            return !matches!(self, Self::Not(inner) if matches!(inner.as_ref(), Self::Always))
                && !matches!(other, Self::Not(inner) if matches!(inner.as_ref(), Self::Always));
        }
        let mut vars = Vec::new();
        self.collect_vars(&mut vars);
        other.collect_vars(&mut vars);
        if vars.len() > 12 {
            return true;
        }
        let total = 1_usize << vars.len();
        for mask in 0..total {
            let mut ctx = WhenContext::empty();
            for (bit, &flag) in vars.iter().enumerate() {
                if (mask & (1 << bit)) != 0 {
                    ctx |= flag;
                }
            }
            if self.matches(ctx) && other.matches(ctx) {
                return true;
            }
        }
        false
    }

    fn collect_vars(&self, out: &mut Vec<WhenContext>) {
        match self {
            Self::Always => {}
            Self::Var(flag) => {
                if !out.contains(flag) {
                    out.push(*flag);
                }
            }
            Self::Not(inner) => inner.collect_vars(out),
            Self::And(items) | Self::Or(items) => {
                for item in items {
                    item.collect_vars(out);
                }
            }
        }
    }
}
