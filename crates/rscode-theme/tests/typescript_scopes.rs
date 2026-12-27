//! TypeScript scopes in the embedded VS Code themes.

use rscode_syntax::{CaptureStyleId, HighlightSpan, textmate_scope_to_capture_style_id};
use rscode_theme::{SyntaxCapture, ThemePackage};

#[test]
fn contextual_punctuation_follows_the_canonical_captures() {
    assert_eq!(SyntaxCapture::COUNT, 34);
    for (index, capture) in SyntaxCapture::ALL.iter().enumerate() {
        assert_eq!(usize::from(capture.style_id().0), index);
    }
    assert_eq!(CaptureStyleId::BLOCK_PUNCTUATION.0, 34);
    assert_eq!(CaptureStyleId::EMBEDDED_PUNCTUATION.0, 35);
    assert_eq!(ThemePackage::dark_2026().syntax_table.len(), 36);
}

#[test]
fn typescript_punctuation_inherits_the_nearest_theme_scope() {
    for (theme, base, block_fallback) in [
        (
            ThemePackage::dark_2026(),
            ThemePackage::dark_plus(),
            SyntaxCapture::Property,
        ),
        (
            ThemePackage::light_2026(),
            ThemePackage::light_plus(),
            SyntaxCapture::Property,
        ),
        (
            ThemePackage::dark_modern(),
            ThemePackage::dark_plus(),
            SyntaxCapture::Default,
        ),
    ] {
        let fg = |id| theme.style_for(id).fg;
        let scope_fg = |name: &str| fg(textmate_scope_to_capture_style_id(name));
        let editor = Some(theme.colors.editor_fg);
        // TypeScript.tmLanguage.json: the interface body doesn't introduce meta.block.
        for (scope, capture) in [
            ("keyword.control.export.ts", SyntaxCapture::KeywordControl),
            ("entity.name.type.interface.ts", SyntaxCapture::Interface),
            ("support.type.primitive.ts", SyntaxCapture::BuiltinType),
        ] {
            assert_eq!(scope_fg(scope), base.style_for(capture.style_id()).fg);
        }
        assert_eq!(scope_fg("punctuation.terminator.statement.ts"), editor);
        // The bundled themes give storage.type and keyword the same foreground.
        for scope in [
            "storage.type.interface.ts",
            "storage.type.function.arrow.ts",
        ] {
            assert_eq!(scope_fg(scope), fg(SyntaxCapture::Keyword.style_id()));
        }
        assert_eq!(
            scope_fg("string.template.ts"),
            fg(SyntaxCapture::String.style_id())
        );
        // dark_vs/light_vs define keyword.operator and meta.embedded independently of editor.foreground.
        let operator = Some(base.colors.editor_fg);
        assert_eq!(
            fg(SyntaxCapture::from_capture_name(
                "keyword.operator.type.annotation.ts"
            )),
            operator
        );
        assert_eq!(fg(CaptureStyleId::EMBEDDED_PUNCTUATION), operator);
        assert_eq!(fg(SyntaxCapture::Punctuation.style_id()), editor);
        for scope in ["begin", "end"] {
            let name = format!("punctuation.definition.template-expression.{scope}.ts");
            assert_eq!(
                scope_fg(&name),
                fg(SyntaxCapture::TemplateExpression.style_id())
            );
            assert_eq!(
                fg(SyntaxCapture::from_capture_name(&name)),
                base.style_for(SyntaxCapture::Keyword.style_id()).fg
            );
        }
        let block = HighlightSpan {
            byte_range: 0..1,
            style_id: CaptureStyleId::BLOCK_PUNCTUATION,
            bracket_class: Some(0),
        };
        // 2026 themes group meta.block with the variable.other foreground.
        let expected = fg(block_fallback.style_id());
        assert_eq!(theme.style_for_span(&block, false).fg, expected);
        assert_eq!(
            theme.style_for_span(&block, true).fg,
            theme.colors.bracket_foreground(0)
        );
    }
}
