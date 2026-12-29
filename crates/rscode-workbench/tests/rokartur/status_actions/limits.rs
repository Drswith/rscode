use super::support::{Desktop, Fixture, icon};
use super::{file, labels};
use lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};

fn publish(ws: &Fixture, h: &mut Desktop, count: u32) {
    let diagnostics = (0..count)
        .map(|line| Diagnostic {
            range: Range::new(Position::new(line, 0), Position::new(line, 1)),
            message: format!("problem {}", line + 1),
            severity: Some(DiagnosticSeverity::ERROR),
            ..Default::default()
        })
        .collect();
    let path = ws.0.join("a.txt");
    h.app
        .diagnostics_mut_for_test()
        .set_diagnostics(path.clone(), Some(&ws.0), diagnostics);
    h.frame();
    h.settle();
    assert_eq!(
        h.app
            .diagnostics()
            .diagnostics_for_path(&path, Some(&ws.0))
            .len(),
        count as usize
    );
}
// Plain text has no syntax provider badge. A warning in the combined
// language status entry uses the bracket-dot glyph.
fn warning(h: &Desktop) -> bool {
    labels(h).contains(&icon("bracket-dot"))
}
#[test]
#[ignore = "explicit difference suite"]
fn diagnostics_limit_warning_appears_only_above_five_thousand() {
    let (ws, mut h) = file("a.txt", "text\n");
    let shown = [5000, 5001, 5000].map(|n| {
        publish(&ws, &mut h, n);
        warning(&h)
    });
    assert!(
        shown == [false, true, false],
        "[RK-4622] diagnostic limit badge at 5000, 5001, 5000 {shown:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn diagnostics_limit_warning_follows_visibility_setting() {
    let (ws, mut h) = file("a.txt", "text\n");
    publish(&ws, &mut h, 5001);
    let mut shown = vec![warning(&h)];
    for visible in [false, true] {
        let raw = serde_json::json!({"problems.visibility":visible}).to_string();
        h.app.apply_settings_jsonc(Some(&raw), None).unwrap();
        h.frame();
        h.settle();
        shown.push(warning(&h));
    }
    assert!(
        shown == [true, false, true],
        "[RK-4623] diagnostic limit badge across visibility changes {shown:?}"
    );
}
