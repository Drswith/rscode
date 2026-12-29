use super::{local, texts};
use std::fs;

#[test]
#[ignore = "explicit difference suite"]
fn missing_root_in_a_workspace_displays_an_error_marker() {
    let (ws, mut h) = local();
    let file = ws.0.join("two.code-workspace");
    fs::create_dir(ws.0.join("present")).unwrap();
    fs::write(
        &file,
        r#"{"folders":[{"path":"present"},{"path":"missing"}]}"#,
    )
    .unwrap();
    assert!(h.app.preview_theme("dark-modern"));
    let opened = h.app.open_workspace_file(&file);
    opened.unwrap();
    h.frame();
    h.settle();
    let area = h.app.last_layout.side_bar_rect.unwrap();
    let rows = texts(&h, area);
    assert!(rows.iter().any(|v| v.eq_ignore_ascii_case("present")));
    assert!(
        rows.iter().any(|v| v.eq_ignore_ascii_case("missing")) && rows.iter().any(|v| v == "!"),
        "[RK-4875] missing root does not show the error marker"
    );
}
