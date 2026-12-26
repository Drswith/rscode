//! Spatial mapping from `cua-pair` diff-cluster bounding boxes to `ref-dom-boxes.json`
//! selectors and `$VSCODE_SRC` `.css`/`.ts` source hints (`ADR-0011` Decision 0 & A).

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Axis-aligned logical bounding box (`1280×800` coordinate space).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterRect {
    /// Left pixel coordinate.
    pub x: u32,
    /// Top pixel coordinate.
    pub y: u32,
    /// Width in logical pixels.
    pub width: u32,
    /// Height in logical pixels.
    pub height: u32,
}

/// Indexed DOM node rectangle loaded from `specs/vscode-1.151.1-ref/ref-dom-boxes.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct RefDomNode {
    /// State name in `ref-dom-boxes.json` (e.g. `"initial"`, `"command_palette"`).
    pub state: String,
    /// Node key in `nodes` (e.g. `"command_center"`, `"sidebar"`).
    pub node_key: String,
    /// Raw DOM `class_name` value.
    pub class_name: String,
    /// Rounded logical rect `(x, y, w, h)`.
    pub x: f64,
    /// Top logical coordinate.
    pub y: f64,
    /// Width in logical pixels.
    pub width: f64,
    /// Height in logical pixels.
    pub height: f64,
}

/// Spatial hit-test match linking a diff cluster to a VS Code DOM component & CSS hints.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DomSelectorHint {
    /// State name from `ref-dom-boxes.json`.
    pub state: String,
    /// Node key (e.g. `"command_center"`).
    pub node_key: String,
    /// CSS-like selector derived from `class_name`.
    pub selector: String,
    /// Fraction of the cluster area overlapped by this node (`0.0..=1.0`).
    pub cluster_coverage: f64,
    /// Authoritative `$VSCODE_SRC` `.css`/`.ts` paths from `ADR-0011`.
    pub vscode_src_hints: Vec<String>,
}

/// Loaded `ref-dom-boxes.json` spatial lookup table.
#[derive(Clone, Debug, Default)]
pub struct RefDomBoxIndex {
    nodes: Vec<RefDomNode>,
}

impl RefDomBoxIndex {
    /// Loads and indexes `specs/vscode-1.151.1-ref/ref-dom-boxes.json`.
    pub fn load(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("failed reading `{}`: {e}", path.display()))?;
        let val: Value = serde_json::from_str(&raw)
            .map_err(|e| format!("failed parsing `{}`: {e}", path.display()))?;
        Ok(Self::from_json(&val))
    }

    /// Parses a `ref-dom-boxes.json` [`Value`] into a searchable spatial index.
    #[must_use]
    pub fn from_json(val: &Value) -> Self {
        let mut nodes = Vec::new();
        if let Some(states) = val.get("states").and_then(Value::as_object) {
            for (state_name, state_val) in states {
                let Some(map) = state_val.get("nodes").and_then(Value::as_object) else {
                    continue;
                };
                for (node_key, node_val) in map {
                    let Some(rect) = node_val.get("rect").and_then(Value::as_object) else {
                        continue;
                    };
                    let x = rect.get("x").and_then(Value::as_f64).unwrap_or(0.0);
                    let y = rect.get("y").and_then(Value::as_f64).unwrap_or(0.0);
                    let width = rect.get("width").and_then(Value::as_f64).unwrap_or(0.0);
                    let height = rect.get("height").and_then(Value::as_f64).unwrap_or(0.0);
                    if width <= 0.0 || height <= 0.0 {
                        continue;
                    }
                    let class_name = node_val
                        .get("class_name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    nodes.push(RefDomNode {
                        state: state_name.clone(),
                        node_key: node_key.clone(),
                        class_name,
                        x,
                        y,
                        width,
                        height,
                    });
                }
            }
        }
        Self { nodes }
    }

    /// Total indexed node rectangles.
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Returns `true` if no DOM nodes are indexed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Returns the top matching DOM selector hints for `cluster` inside `preferred_states`.
    ///
    /// Prefers smaller, more specific overlapping nodes over the full-viewport `workbench` box.
    #[must_use]
    pub fn match_cluster(
        &self,
        cluster: ClusterRect,
        preferred_states: &[&str],
        max_hits: usize,
    ) -> Vec<DomSelectorHint> {
        let cluster_area = f64::from(cluster.width.max(1)) * f64::from(cluster.height.max(1));
        let mut candidates: Vec<(bool, f64, f64, &RefDomNode)> = Vec::new();
        for node in &self.nodes {
            if !preferred_states.is_empty() && !preferred_states.contains(&node.state.as_str()) {
                continue;
            }
            let inter = intersection_area(cluster, node);
            if inter <= 0.0 {
                continue;
            }
            let coverage = (inter / cluster_area).clamp(0.0, 1.0);
            let node_area = node.width * node.height;
            let is_root = node.node_key == "workbench";
            // Prefer non-root nodes, high cluster coverage, and tighter node area.
            candidates.push((!is_root, coverage, node_area, node));
        }
        if candidates.is_empty() && !preferred_states.is_empty() {
            return self.match_cluster(cluster, &[], max_hits);
        }
        candidates.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| {
                    let a_score = a.1 / (1.0 + (a.2 / 250_000.0).ln_1p());
                    let b_score = b.1 / (1.0 + (b.2 / 250_000.0).ln_1p());
                    b_score.total_cmp(&a_score)
                })
                .then_with(|| a.2.total_cmp(&b.2))
        });

        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        for (_, coverage, _, node) in candidates {
            let key = (node.state.as_str(), node.node_key.as_str());
            if !seen.insert(key) {
                continue;
            }
            out.push(DomSelectorHint {
                state: node.state.clone(),
                node_key: node.node_key.clone(),
                selector: class_to_selector(&node.class_name, &node.node_key),
                cluster_coverage: (coverage * 1000.0).round() / 1000.0,
                vscode_src_hints: vscode_src_hints_for(&node.state, &node.node_key, &node.class_name),
            });
            if out.len() >= max_hits {
                break;
            }
        }
        out
    }
}

fn intersection_area(c: ClusterRect, n: &RefDomNode) -> f64 {
    let cx0 = f64::from(c.x);
    let cy0 = f64::from(c.y);
    let cx1 = cx0 + f64::from(c.width);
    let cy1 = cy0 + f64::from(c.height);
    let nx0 = n.x;
    let ny0 = n.y;
    let nx1 = n.x + n.width;
    let ny1 = n.y + n.height;
    let ix = (cx1.min(nx1) - cx0.max(nx0)).max(0.0);
    let iy = (cy1.min(ny1) - cy0.max(ny0)).max(0.0);
    ix * iy
}

fn class_to_selector(class_name: &str, fallback_key: &str) -> String {
    let classes: Vec<&str> = class_name
        .split_whitespace()
        .filter(|c| !c.is_empty())
        .take(3)
        .collect();
    if classes.is_empty() {
        format!("#{fallback_key}")
    } else {
        format!(".{}", classes.join("."))
    }
}

/// Maps a DOM node/state to authoritative `$VSCODE_SRC` `.css`/`.ts` paths (`ADR-0011` table).
#[must_use]
pub fn vscode_src_hints_for(state: &str, node_key: &str, class_name: &str) -> Vec<String> {
    let hay = format!("{state} {node_key} {class_name}").to_lowercase();
    let mut hints = Vec::new();
    let mut push = |p: &str| {
        if !hints.iter().any(|existing: &String| existing == p) {
            hints.push(p.to_owned());
        }
    };
    if hay.contains("titlebar") || hay.contains("command_center") || hay.contains("command-center") {
        push("$VSCODE_SRC/src/vs/workbench/browser/parts/titlebar/media/titlebarpart.css");
        push("$VSCODE_SRC/src/vs/workbench/browser/parts/titlebar/browser/commandCenterControl.ts");
    }
    if hay.contains("quick") || hay.contains("command_palette") || hay.contains("keybinding_key") {
        push("$VSCODE_SRC/src/vs/platform/quickinput/browser/media/quickInput.css");
        push("$VSCODE_SRC/src/vs/platform/quickinput/browser/quickInputList.ts");
    }
    if hay.contains("activitybar") || hay.contains("modern-ui") || hay.contains("workbench") {
        push("$VSCODE_SRC/src/vs/workbench/browser/media/style.css");
    }
    if hay.contains("tabs") || hay.contains("active_tab") || hay.contains("editor_actions") {
        push("$VSCODE_SRC/src/vs/workbench/browser/parts/editor/media/editortabscontrol.css");
        push("$VSCODE_SRC/src/vs/workbench/contrib/modernUI/browser/media/tabs.css");
    }
    if hay.contains("breadcrumb") {
        push("$VSCODE_SRC/src/vs/workbench/browser/parts/editor/media/breadcrumbscontrol.css");
        push("$VSCODE_SRC/src/vs/workbench/browser/parts/editor/browser/breadcrumbsPicker.ts");
    }
    if hay.contains("sidebar") || hay.contains("explorer") {
        push("$VSCODE_SRC/src/vs/workbench/contrib/files/browser/media/");
        push("$VSCODE_SRC/src/vs/base/browser/ui/splitview/paneview.css");
    }
    if hay.contains("search") && !hay.contains("quick") {
        push("$VSCODE_SRC/src/vs/workbench/contrib/search/browser/media/");
    }
    if hay.contains("scm") {
        push("$VSCODE_SRC/src/vs/workbench/contrib/scm/browser/media/");
    }
    if hay.contains("debug") && !hay.contains("console") {
        push("$VSCODE_SRC/src/vs/workbench/contrib/debug/browser/media/");
    }
    if hay.contains("extension") {
        push("$VSCODE_SRC/src/vs/workbench/contrib/extensions/browser/media/");
    }
    if hay.contains("panel") || hay.contains("terminal") {
        push("$VSCODE_SRC/src/vs/workbench/browser/parts/panel/media/panelpart.css");
        push("$VSCODE_SRC/src/vs/workbench/contrib/terminal/browser/media/");
    }
    if hay.contains("settings") || hay.contains("keybindings") {
        push("$VSCODE_SRC/src/vs/workbench/contrib/preferences/browser/media/settingsEditor2.css");
        push("$VSCODE_SRC/src/vs/workbench/contrib/preferences/browser/media/keybindingsEditor.css");
    }
    if hay.contains("notification") {
        push("$VSCODE_SRC/src/vs/workbench/browser/parts/notifications/media/notificationsToasts.css");
        push("$VSCODE_SRC/src/vs/workbench/browser/parts/notifications/media/notificationsCenter.css");
    }
    if hay.contains("hover") {
        push("$VSCODE_SRC/src/vs/platform/hover/browser/hover.css");
        push("$VSCODE_SRC/src/vs/editor/contrib/hover/browser/hover.css");
    }
    if hay.contains("menu") {
        push("$VSCODE_SRC/src/vs/base/browser/ui/menu/menu.ts");
        push("$VSCODE_SRC/src/vs/base/browser/ui/menu/menubar.css");
    }
    if hay.contains("status") {
        push("$VSCODE_SRC/src/vs/workbench/browser/parts/statusbar/media/statusbarpart.css");
    }
    drop(push);
    if hay.contains("editor") && hints.is_empty() {
        hints.push("$VSCODE_SRC/src/vs/workbench/browser/parts/editor/media/editorpart.css".to_owned());
    }
    if hints.is_empty() {
        hints.push("$VSCODE_SRC/src/vs/workbench/browser/media/style.css".to_owned());
    }
    hints
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn spatial_hit_testing_maps_titlebar_sidebar_and_palette_rects() {
        let ref_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../specs/vscode-1.151.1-ref/ref-dom-boxes.json");
        let idx = RefDomBoxIndex::load(&ref_path).expect("load ref-dom-boxes.json");
        assert!(idx.len() > 20, "expected indexed nodes, got {}", idx.len());

        let cc_hits = idx.match_cluster(
            ClusterRect { x: 450, y: 8, width: 120, height: 20 },
            &["initial"],
            3,
        );
        assert!(!cc_hits.is_empty());
        assert!(
            cc_hits.iter().any(|h| h.node_key.contains("command_center")),
            "expected command_center hit, got {cc_hits:?}"
        );
        assert!(
            cc_hits[0]
                .vscode_src_hints
                .iter()
                .any(|p| p.contains("titlebarpart.css"))
        );

        let sb_hits = idx.match_cluster(
            ClusterRect { x: 60, y: 80, width: 180, height: 220 },
            &["initial"],
            3,
        );
        assert!(
            sb_hits.iter().any(|h| h.node_key == "sidebar"),
            "expected sidebar hit, got {sb_hits:?}"
        );

        let pal_hits = idx.match_cluster(
            ClusterRect { x: 360, y: 15, width: 400, height: 80 },
            &["command_palette"],
            3,
        );
        assert!(
            pal_hits
                .iter()
                .any(|h| h.state == "command_palette" && h.selector.contains("quick-input")),
            "expected command_palette hit, got {pal_hits:?}"
        );
    }
}
