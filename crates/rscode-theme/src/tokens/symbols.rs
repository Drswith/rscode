//! VS Code 1.151.1 editor/contrib/symbolIcons/browser/symbolIcons.ts.
//! Keep the Codicon aliases and registry keys together. No string construction during painting.
use super::{Rgba8, WorkbenchColors};

const SYMBOLS: &[(&str, &str)] = &[
    ("symbol-array", "symbolIcon.arrayForeground"),
    ("symbol-boolean", "symbolIcon.booleanForeground"),
    ("symbol-class", "symbolIcon.classForeground"),
    ("symbol-color", "symbolIcon.colorForeground"),
    ("symbol-constant", "symbolIcon.constantForeground"),
    ("symbol-constructor", "symbolIcon.constructorForeground"),
    ("symbol-enum", "symbolIcon.enumeratorForeground"),
    ("symbol-enum-member", "symbolIcon.enumeratorMemberForeground"),
    ("symbol-event", "symbolIcon.eventForeground"),
    ("symbol-field", "symbolIcon.fieldForeground"),
    ("symbol-file", "symbolIcon.fileForeground"),
    ("symbol-folder", "symbolIcon.folderForeground"),
    ("symbol-function", "symbolIcon.functionForeground"),
    ("symbol-interface", "symbolIcon.interfaceForeground"),
    ("symbol-key", "symbolIcon.keyForeground"),
    ("symbol-keyword", "symbolIcon.keywordForeground"),
    ("symbol-method", "symbolIcon.methodForeground"),
    ("symbol-module", "symbolIcon.moduleForeground"),
    ("symbol-namespace", "symbolIcon.namespaceForeground"),
    ("symbol-null", "symbolIcon.nullForeground"),
    ("symbol-number", "symbolIcon.numberForeground"),
    ("symbol-object", "symbolIcon.objectForeground"),
    ("symbol-operator", "symbolIcon.operatorForeground"),
    ("symbol-package", "symbolIcon.packageForeground"),
    ("symbol-property", "symbolIcon.propertyForeground"),
    ("symbol-reference", "symbolIcon.referenceForeground"),
    ("symbol-snippet", "symbolIcon.snippetForeground"),
    ("symbol-string", "symbolIcon.stringForeground"),
    ("symbol-struct", "symbolIcon.structForeground"),
    ("symbol-text", "symbolIcon.textForeground"),
    ("symbol-type-parameter", "symbolIcon.typeParameterForeground"),
    ("symbol-unit", "symbolIcon.unitForeground"),
    ("symbol-variable", "symbolIcon.variableForeground"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SymbolColors([Option<Rgba8>; SYMBOLS.len()]);

impl SymbolColors {
    pub(super) const fn new(dark: bool) -> Self {
        let mut values = [None; SYMBOLS.len()];
        let mut i = 0;
        while i < values.len() {
            values[i] = match SYMBOLS[i].0.as_bytes() {
                b"symbol-class" | b"symbol-enum" | b"symbol-event" => Some(Rgba8::rgb(if dark { 0xEE9D28 } else { 0xD67E00 })),
                b"symbol-constructor" | b"symbol-function" | b"symbol-method" => Some(Rgba8::rgb(if dark { 0xB180D7 } else { 0x652D90 })),
                b"symbol-enum-member" | b"symbol-field" | b"symbol-interface" | b"symbol-variable" => Some(Rgba8::rgb(if dark { 0x75BEFF } else { 0x007ACC })),
                _ => None,
            };
            i += 1;
        }
        Self(values)
    }

    pub(super) fn set(&mut self, key: &str, color: Rgba8) {
        if let Some(i) = SYMBOLS.iter().position(|&(_, token)| token == key) {
            self.0[i] = Some(color);
        }
    }
}

impl WorkbenchColors {
    /// Resolve a symbol Codicon, falling back to the workbench foreground.
    #[must_use]
    pub fn symbol_icon_fg(&self, codicon: &str) -> Rgba8 {
        SYMBOLS.iter().position(|&(name, _)| name == codicon)
            .and_then(|i| self.symbols.0[i])
            .unwrap_or(self.foreground)
    }
}
