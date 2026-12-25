#!/usr/bin/env node
/**
 * Live DOM box & computed style dumper for VS Code 1.151.1 (`source: "live_dom"`).
 *
 * Drives `/Applications/Visual Studio Code.app/Contents/MacOS/Code` via Playwright
 * `_electron.launch` at 1280x800, 1x scale, sRGB, clean temp profile, zero workspace trust.
 * Strictly forbids `open`, `osascript`, and `BrowserWindow.focus()`.
 *
 * Captures `boundingBox` & `getComputedStyle` across:
 *   - initial screen (verifies sideBarWidth = 300)
 *   - 5 Activity Bar views (Explorer, Search, Source Control, Run & Debug, Extensions)
 *   - 4 bottom panel tabs (Problems, Output, Debug Console, Terminal)
 *   - Split terminal (side-by-side panes + sash)
 *   - Breadcrumb picker overlay
 *   - Notifications center (empty & non-empty)
 *   - Command palette (`>`)
 *   - Settings editor & Keyboard Shortcuts modal recorder (`Define Keybinding`)
 *   - Hover Tooltip card
 *   - Live context menus (`ExplorerContext`, `EditorTitleContext`, `TitleBarContext`,
 *     `StatusBarContext`, `ActivityBarContext`, `PanelTitleContext`, `TerminalInstanceContext`)
 */

import path from "node:path";
import {
  OUT_DIR,
  VIEWPORT_H,
  VIEWPORT_W,
  launchIsolatedVscode,
  loadPlaywright,
  writeJson,
} from "./common.mjs";

async function installProbe(win) {
  await win.evaluate(() => {
    function snap(el) {
      if (!el) return null;
      const r = el.getBoundingClientRect();
      if (r.width <= 0 && r.height <= 0) return null;
      const cs = getComputedStyle(el);
      return {
        tag: el.tagName.toLowerCase(),
        class_name: typeof el.className === "string" ? el.className.slice(0, 180) : "",
        rect: {
          x: Math.round(r.x * 100) / 100,
          y: Math.round(r.y * 100) / 100,
          width: Math.round(r.width * 100) / 100,
          height: Math.round(r.height * 100) / 100,
        },
        style: {
          display: cs.display,
          padding: cs.padding,
          margin: cs.margin,
          border: cs.border,
          borderTopWidth: cs.borderTopWidth,
          borderBottomWidth: cs.borderBottomWidth,
          borderLeftWidth: cs.borderLeftWidth,
          borderRightWidth: cs.borderRightWidth,
          borderRadius: cs.borderRadius,
          fontSize: cs.fontSize,
          fontWeight: cs.fontWeight,
          fontFamily: cs.fontFamily.slice(0, 120),
          lineHeight: cs.lineHeight,
          color: cs.color,
          backgroundColor: cs.backgroundColor,
          gap: cs.gap,
        },
      };
    }

    function snapAll(selectors) {
      const out = {};
      for (const [name, sel] of Object.entries(selectors)) {
        const el = document.querySelector(sel);
        const s = snap(el);
        if (s) out[name] = s;
      }
      return out;
    }

    function findMenuDeep(root) {
      if (!root) return null;
      const direct = root.querySelector(".monaco-menu");
      if (direct && direct.getBoundingClientRect().height > 0) return direct;
      for (const host of root.querySelectorAll(".shadow-root-host")) {
        if (host.shadowRoot) {
          const inner = findMenuDeep(host.shadowRoot);
          if (inner) return inner;
        }
      }
      return null;
    }

    function snapVisibleMenu() {
      const menu = findMenuDeep(document);
      if (!menu) return null;
      const items = [...menu.querySelectorAll(".action-item")]
        .filter((el) => el.getBoundingClientRect().height > 0)
        .map((el) => {
          const isSep = !!el.querySelector(".action-label.separator, .separator");
          if (isSep) return { kind: "separator" };
          const label = el.querySelector(".action-label")?.textContent?.trim() || "";
          const keybinding = el.querySelector(".keybinding")?.textContent?.trim() || null;
          const hasSubmenu = !!el.querySelector(".submenu-indicator");
          const menuItem = el.querySelector(".action-menu-item");
          const checked = menuItem?.getAttribute("aria-checked") === "true";
          const disabled =
            menuItem?.classList.contains("disabled") ||
            menuItem?.getAttribute("aria-disabled") === "true";
          return {
            kind: hasSubmenu ? "submenu" : "item",
            label,
            keybinding,
            checked,
            disabled,
          };
        });
      return {
        box: snap(menu),
        item_count: items.filter((i) => i.kind !== "separator").length,
        items,
      };
    }

    window.__refDump = { snap, snapAll, snapVisibleMenu };
  });
}

async function openCommandPalette(win, text) {
  await win.keyboard.press("Escape");
  await win.waitForTimeout(120);
  await win.locator(".command-center-quick-pick").click();
  await win.waitForSelector(".quick-input-widget", { timeout: 8000 });
  await win.keyboard.type(text);
  await win.waitForTimeout(350);
}

async function runCommand(win, label) {
  await openCommandPalette(win, `>${label}`);
  await win.keyboard.press("Enter");
  await win.waitForTimeout(550);
}

async function clickActivityView(win, label) {
  const isChecked = await win.evaluate((lbl) => {
    const items = [...document.querySelectorAll(".part.activitybar .action-item")];
    const match = items.find((item) => {
      const a = item.querySelector("a[aria-label]");
      return a && (a.getAttribute("aria-label") || "").includes(lbl);
    });
    return match ? match.classList.contains("checked") : false;
  }, label);
  const sidebarVisible = await win.evaluate(() => {
    const sb = document.querySelector(".part.sidebar");
    return sb ? sb.getBoundingClientRect().width > 10 : false;
  });
  if (isChecked && sidebarVisible) return;
  const loc = win.locator(`.part.activitybar .action-item a[aria-label*="${label}"]`).first();
  if (await loc.count()) {
    await loc.click();
    await win.waitForTimeout(450);
  }
}

async function openAndSnapshotMenu(win, x, y, name) {
  await win.keyboard.press("Escape");
  await win.waitForTimeout(120);
  await win.mouse.click(x, y, { button: "right" });
  const appeared = await win
    .waitForSelector(".monaco-menu", { timeout: 3000 })
    .then(() => true)
    .catch(() => false);
  if (!appeared) {
    return { name, captured: false, reason: "menu did not open" };
  }
  await win.waitForTimeout(200);
  const data = await win.evaluate(() => window.__refDump.snapVisibleMenu());
  await win.keyboard.press("Escape");
  await win.waitForTimeout(150);
  return { name, captured: !!data, source: "live_dom", ...(data || {}) };
}

export async function dumpDomBoxes() {
  const playwright = loadPlaywright();
  const states = {};
  const liveMenus = {};
  let versions = null;
  let liveKeybindings = null;

  // Main live capture session (Dark 2026 Modern UI, no startup toast)
  const session = await launchIsolatedVscode(playwright, {
    mode: "dark_2026_modern",
    colorTheme: "Dark 2026",
    modernUI: true,
    withTasksToast: false,
  });

  try {
    const { win } = session;
    versions = session.versions;
    await installProbe(win);

    // 1. Open src/app.ts so tabs, breadcrumbs, and editor are populated
    await openCommandPalette(win, "app.ts");
    await win.keyboard.press("Enter");
    await win.waitForTimeout(650);

    // 2. Initial screen state
    states.initial = {
      source: "live_dom",
      nodes: await win.evaluate(() =>
        window.__refDump.snapAll({
          workbench: ".monaco-workbench",
          titlebar: ".part.titlebar",
          titlebar_center: ".titlebar-center",
          command_center: ".command-center-center",
          command_center_quick_pick: ".command-center-quick-pick",
          activitybar: ".part.activitybar",
          activitybar_active_item: ".part.activitybar .composite-bar .action-item.checked",
          sidebar: ".part.sidebar",
          sidebar_title: ".part.sidebar .composite.title",
          editor: ".part.editor",
          tabs_container: ".tabs-and-actions-container",
          active_tab: ".tab.active",
          breadcrumbs: ".monaco-breadcrumbs",
          editor_lines: ".monaco-editor .view-lines",
          statusbar: ".part.statusbar",
          scrollbar_vertical: ".explorer-folders-view .scrollbar.vertical .slider",
          sash_sidebar: ".monaco-sash.vertical",
        })
      ),
    };

    // 3. Five Activity Bar views
    for (const [key, label] of [
      ["explorer", "Explorer"],
      ["search", "Search"],
      ["scm", "Source Control"],
      ["debug", "Run and Debug"],
      ["extensions", "Extensions"],
    ]) {
      await clickActivityView(win, label);
      await win.waitForTimeout(350);
      states[`view_${key}`] = {
        source: "live_dom",
        nodes: await win.evaluate(() =>
          window.__refDump.snapAll({
            sidebar: ".part.sidebar",
            sidebar_title: ".part.sidebar .composite.title",
            sidebar_title_actions: ".part.sidebar .title-actions",
            search_input: ".search-widget .search-container .monaco-inputbox",
            scm_input: ".scm-editor",
            scm_commit_button: ".monaco-button-dropdown",
            debug_welcome: ".welcome-view-content",
            ext_search_input: ".extensions-search-container .monaco-inputbox",
            pane_header: ".part.sidebar .pane-header",
          })
        ),
      };
    }
    await clickActivityView(win, "Explorer");
    await win.waitForTimeout(250);

    // 4. Four bottom panel tabs
    await runCommand(win, "View: Toggle Panel");
    await win.waitForTimeout(450);
    for (const [key, cmd] of [
      ["problems", "View: Show Problems"],
      ["output", "Output: Focus on Output View"],
      ["debug_console", "Debug Console: Focus on Debug Console View"],
      ["terminal", "Terminal: Focus on Terminal View"],
    ]) {
      await runCommand(win, cmd);
      await win.waitForTimeout(350);
      states[`panel_${key}`] = {
        source: "live_dom",
        nodes: await win.evaluate(() =>
          window.__refDump.snapAll({
            panel: ".part.panel",
            panel_title: ".part.panel .composite.title",
            panel_active_tab: ".part.panel .panel-switcher-container .action-item.checked",
            panel_actions: ".part.panel .title-actions",
            markers_tree: ".markers-panel-container",
            output_view: ".output-view",
            repl_view: ".repl",
            terminal_wrapper: ".terminal-wrapper",
            terminal_tabs: ".terminal-tabs-entry",
          })
        ),
      };
    }

    // 5. Split terminal
    await runCommand(win, "Terminal: Split Terminal");
    await win.waitForTimeout(550);
    states.split_terminal = {
      source: "live_dom",
      pane_count: await win.evaluate(
        () => document.querySelectorAll(".terminal-groups-container .terminal-wrapper").length
      ),
      nodes: await win.evaluate(() =>
        window.__refDump.snapAll({
          panel: ".part.panel",
          terminal_group: ".terminal-groups-container .split-view-container",
          terminal_sash: ".terminal-groups-container .monaco-sash.vertical",
          terminal_tabs_sidebar: ".terminal-tabs-container",
        })
      ),
    };
    await runCommand(win, "View: Toggle Panel");
    await win.waitForTimeout(250);

    // 6. Breadcrumb picker overlay
    const bcRect = await win.evaluate(() => {
      const seg = document.querySelector(".monaco-breadcrumbs .monaco-breadcrumb-item");
      if (!seg) return null;
      const r = seg.getBoundingClientRect();
      return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
    });
    if (bcRect) {
      await win.mouse.click(bcRect.x, bcRect.y);
      await win.waitForTimeout(350);
      states.breadcrumb_picker = {
        source: "live_dom",
        nodes: await win.evaluate(() =>
          window.__refDump.snapAll({
            picker: ".monaco-breadcrumbs-picker",
            picker_tree: ".monaco-breadcrumbs-picker .monaco-list",
            picker_row: ".monaco-breadcrumbs-picker .monaco-list-row",
          })
        ),
      };
      await win.keyboard.press("Escape");
      await win.waitForTimeout(150);
    }

    // 7. Notifications center (empty)
    await win.locator(".part.statusbar .statusbar-item[id='status.notifications']").click().catch(() => {});
    await win.waitForTimeout(300);
    states.notifications_empty = {
      source: "live_dom",
      nodes: await win.evaluate(() =>
        window.__refDump.snapAll({
          center: ".notifications-center",
          center_header: ".notifications-center-header",
          center_title: ".notifications-center-header-title",
          center_body: ".notifications-list-container",
        })
      ),
    };
    await win.keyboard.press("Escape");
    await win.waitForTimeout(150);

    // 8. Command palette (`>`)
    await openCommandPalette(win, ">View: Toggle");
    await win.waitForTimeout(300);
    states.command_palette = {
      source: "live_dom",
      nodes: await win.evaluate(() =>
        window.__refDump.snapAll({
          widget: ".quick-input-widget",
          input: ".quick-input-box .monaco-inputbox",
          first_row: ".quick-input-list .monaco-list-row",
          keybinding_label: ".quick-input-list .monaco-keybinding",
          keybinding_key: ".quick-input-list .monaco-keybinding-key",
        })
      ),
    };
    await win.keyboard.press("Escape");
    await win.waitForTimeout(150);

    // 9. Settings Editor
    await runCommand(win, "Preferences: Open Settings (UI)");
    await win.waitForTimeout(600);
    states.settings_editor = {
      source: "live_dom",
      nodes: await win.evaluate(() =>
        window.__refDump.snapAll({
          settings_header: ".settings-header",
          settings_search: ".search-container .monaco-inputbox",
          settings_toc: ".settings-toc-wrapper",
          settings_body: ".settings-body",
          editor_actions: ".editor-actions",
        })
      ),
    };

    // 10. Keyboard Shortcuts & modal recorder (`Define Keybinding`)
    await win.keyboard.press("Escape");
    await win.waitForTimeout(120);
    await win.keyboard.press("Meta+k");
    await win.waitForTimeout(120);
    await win.keyboard.press("Meta+s");
    await win.waitForSelector(".keybindings-body", { timeout: 6000 }).catch(() => {});
    await win.waitForTimeout(500);
    const firstKbRow = await win.evaluate(() => {
      const row = document.querySelector(".keybindings-body .monaco-list-row");
      if (!row) return null;
      const r = row.getBoundingClientRect();
      return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
    });
    states.keybindings_editor = {
      source: "live_dom",
      nodes: await win.evaluate(() =>
        window.__refDump.snapAll({
          header: ".keybindings-header",
          search: ".keybindings-header .monaco-inputbox",
          body: ".keybindings-body",
          row: ".keybindings-body .monaco-list-row",
          keybinding_key: ".keybindings-body .monaco-keybinding-key",
        })
      ),
    };
    if (firstKbRow) {
      await win.mouse.move(firstKbRow.x, firstKbRow.y);
      await win.waitForTimeout(200);
      const editBtn = win.locator(".keybindings-body .monaco-list-row .action-label.codicon-edit").first();
      let opened = false;
      if (await editBtn.count()) {
        await editBtn.click().catch(() => {});
        opened = await win
          .waitForSelector(".defineKeybindingWidget", { timeout: 2500 })
          .then(() => true)
          .catch(() => false);
      }
      if (!opened) {
        await win.mouse.click(firstKbRow.x, firstKbRow.y);
        await win.waitForTimeout(150);
        await win.keyboard.press("Enter");
        opened = await win
          .waitForSelector(".defineKeybindingWidget", { timeout: 2000 })
          .then(() => true)
          .catch(() => false);
      }
      await win.waitForTimeout(200);
      states.keybindings_modal_recorder = {
        source: "live_dom",
        opened,
        nodes: await win.evaluate(() =>
          window.__refDump.snapAll({
            modal: ".defineKeybindingWidget",
            input: ".defineKeybindingWidget .monaco-inputbox",
            message: ".defineKeybindingWidget .message",
          })
        ),
      };
      await win.keyboard.press("Escape");
      await win.waitForTimeout(150);
    }

    // 10b. Dump resolved live Default Keyboard Shortcuts (JSON) directly from VS Code
    await runCommand(win, "Preferences: Open Default Keyboard Shortcuts (JSON)");
    await win.waitForTimeout(800);
    liveKeybindings = await win.evaluate(() => {
      const models = window.monaco?.editor?.getModels?.();
      if (models) {
        for (const m of models) {
          const uri = m.uri?.toString?.() || "";
          if (uri.includes("keybindings.json") || uri.includes("defaultsettings")) {
            return m.getValue();
          }
        }
      }
      return null;
    });
    if (!liveKeybindings) {
      // Fallback: select-all & read clipboard via navigator/execCommand copy
      const edBox = await win.evaluate(() => {
        const el = document.querySelector(".monaco-editor .view-lines");
        if (!el) return null;
        const r = el.getBoundingClientRect();
        return { x: r.x + 100, y: r.y + 80 };
      });
      if (edBox) {
        await win.mouse.click(edBox.x, edBox.y);
        await win.waitForTimeout(150);
        await win.keyboard.press("Meta+a");
        await win.waitForTimeout(100);
        await win.keyboard.press("Meta+c");
        await win.waitForTimeout(250);
        liveKeybindings = await session.app.evaluate(({ clipboard }) => clipboard.readText()).catch(() => null);
      }
    }
    if (typeof liveKeybindings === "string") {
      try {
        const stripped = liveKeybindings
          .split(/\r?\n/)
          .filter((l) => !l.trimStart().startsWith("//"))
          .join("\n");
        const parsed = JSON.parse(stripped);
        liveKeybindings = Array.isArray(parsed) ? parsed : null;
      } catch {
        liveKeybindings = null;
      }
    }
    await win.keyboard.press("Meta+w");
    await win.waitForTimeout(200);

    // 11. Hover Tooltip card (measured titlebar layout toggle)
    const layoutBtnPt = await win.evaluate(() => {
      const btns = [...document.querySelectorAll(".titlebar-right .action-label.codicon")]
        .filter((el) => el.getBoundingClientRect().width > 0);
      const target = btns[1] || btns[0];
      if (!target) return null;
      const r = target.getBoundingClientRect();
      return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
    });
    if (layoutBtnPt) {
      await win.mouse.move(layoutBtnPt.x, layoutBtnPt.y);
      await win.waitForSelector(".monaco-hover.workbench-hover", { timeout: 4000 }).catch(() => {});
      await win.waitForTimeout(250);
    }
    states.hover_tooltip = {
      source: "live_dom",
      nodes: await win.evaluate(() =>
        window.__refDump.snapAll({
          hover: ".monaco-hover.workbench-hover",
          hover_content: ".monaco-hover.workbench-hover .monaco-hover-content",
        })
      ),
    };
    await win.mouse.move(640, 786);
    await win.waitForTimeout(150);

    // 12. Live context menus (verified directly from rendered `.monaco-menu` DOM)
    // TitleBarContext
    const tbPt = await win.evaluate(() => {
      const tb = document.querySelector(".part.titlebar");
      const cc = document.querySelector(".command-center-center");
      if (!tb) return null;
      const r = tb.getBoundingClientRect();
      const x = cc ? cc.getBoundingClientRect().left - 40 : r.left + 120;
      return { x: Math.max(20, x), y: r.top + r.height / 2 };
    });
    if (tbPt) {
      liveMenus.TitleBarContext = await openAndSnapshotMenu(win, tbPt.x, tbPt.y, "TitleBarContext");
    }
    // StatusBarContext
    liveMenus.StatusBarContext = await openAndSnapshotMenu(win, 640, 789, "StatusBarContext");
    // ActivityBarContext
    liveMenus.ActivityBarContext = await openAndSnapshotMenu(win, 24, 520, "ActivityBarContext");
    // EditorTitleContext (tab)
    const tabPt = await win.evaluate(() => {
      const t = document.querySelector(".tab.active");
      if (!t) return null;
      const r = t.getBoundingClientRect();
      return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
    });
    if (tabPt) {
      liveMenus.EditorTitleContext = await openAndSnapshotMenu(win, tabPt.x, tabPt.y, "EditorTitleContext");
    }
    // ExplorerContext (file vs blank)
    await clickActivityView(win, "Explorer");
    await win.waitForTimeout(350);
    const explorerBlank = await win.evaluate(() => {
      const s = document.querySelector(".explorer-folders-view");
      if (!s) return null;
      const r = s.getBoundingClientRect();
      return { x: r.x + 80, y: r.y + r.height - 30 };
    });
    if (explorerBlank) {
      liveMenus.ExplorerContext_blank = await openAndSnapshotMenu(win, explorerBlank.x, explorerBlank.y, "ExplorerContext_blank");
    }
    const readmePt = await win.evaluate(() => {
      const row = [...document.querySelectorAll(".explorer-folders-view .monaco-list-row")].find((el) =>
        (el.textContent || "").includes("README.md")
      );
      if (!row) return null;
      const r = row.getBoundingClientRect();
      return { x: r.x + 80, y: r.y + r.height / 2 };
    });
    if (readmePt) {
      liveMenus.ExplorerContext_file = await openAndSnapshotMenu(win, readmePt.x, readmePt.y, "ExplorerContext_file");
    }
    // Switch back to app.ts & capture EditorContext
    await openCommandPalette(win, "app.ts");
    await win.keyboard.press("Enter");
    await win.waitForSelector(".monaco-editor .view-lines", { timeout: 5000 }).catch(() => {});
    await win.waitForTimeout(450);
    const edPt = await win.evaluate(() => {
      const e = document.querySelector(".monaco-editor .view-lines");
      if (!e) return null;
      const r = e.getBoundingClientRect();
      return { x: r.x + 120, y: r.y + 40 };
    });
    if (edPt) {
      liveMenus.EditorContext = await openAndSnapshotMenu(win, edPt.x, edPt.y, "EditorContext");
    }
    // PanelTitleContext & TerminalInstanceContext
    await runCommand(win, "View: Toggle Panel");
    await win.waitForTimeout(350);
    const panelPt = await win.evaluate(() => {
      const p = document.querySelector(".part.panel .composite.title");
      if (!p) return null;
      const r = p.getBoundingClientRect();
      return { x: r.x + 120, y: r.y + r.height / 2 };
    });
    if (panelPt) {
      liveMenus.PanelTitleContext = await openAndSnapshotMenu(win, panelPt.x, panelPt.y, "PanelTitleContext");
    }
    await runCommand(win, "Terminal: Focus on Terminal View");
    await win.waitForTimeout(450);
    const termPt = await win.evaluate(() => {
      const t = document.querySelector(".terminal-wrapper");
      if (!t) return null;
      const r = t.getBoundingClientRect();
      return { x: r.x + 120, y: r.y + 60 };
    });
    if (termPt) {
      liveMenus.TerminalInstanceContext = await openAndSnapshotMenu(win, termPt.x, termPt.y, "TerminalInstanceContext");
    }
  } finally {
    await session.close();
  }

  // Second lightweight session with startup task notification so non-empty notifications center is captured
  const toastSession = await launchIsolatedVscode(playwright, {
    mode: "dark_2026_modern",
    colorTheme: "Dark 2026",
    modernUI: true,
    withTasksToast: true,
  });
  try {
    const { win } = toastSession;
    await installProbe(win);
    await win.waitForSelector(".notifications-toasts .notification-toast", { timeout: 10000 }).catch(() => {});
    await win.waitForTimeout(300);
    states.notifications_toast = {
      source: "live_dom",
      nodes: await win.evaluate(() =>
        window.__refDump.snapAll({
          toast: ".notifications-toasts .notification-toast",
          list_item: ".notifications-toasts .notification-list-item",
          primary_btn: ".notifications-toasts .monaco-button:not(.secondary)",
          secondary_btn: ".notifications-toasts .monaco-button.secondary",
        })
      ),
    };
    await win.locator(".part.statusbar .statusbar-item[id='status.notifications']").click().catch(() => {});
    await win.waitForTimeout(350);
    states.notifications_non_empty = {
      source: "live_dom",
      nodes: await win.evaluate(() =>
        window.__refDump.snapAll({
          center: ".notifications-center",
          center_header: ".notifications-center-header",
          center_title: ".notifications-center-header-title",
          list_item: ".notifications-center .notification-list-item",
        })
      ),
    };
  } finally {
    await toastSession.close();
  }

  const domPayload = {
    schema_version: 1,
    source: "live_dom",
    capture_engine: "playwright-electron-live",
    vscode_version: versions?.vscode_version || "unknown",
    electron_version: versions?.electron_version || "unknown",
    chrome_version: versions?.chrome_version || "unknown",
    viewport: { width: VIEWPORT_W, height: VIEWPORT_H, device_scale_factor: 1 },
    mode: "dark_2026_modern",
    total_states: Object.keys(states).length,
    total_live_menus: Object.keys(liveMenus).length,
    states,
    live_menus: liveMenus,
  };

  const sha256 = writeJson(path.join(OUT_DIR, "ref-dom-boxes.json"), domPayload);
  return {
    sha256,
    total_states: domPayload.total_states,
    total_live_menus: domPayload.total_live_menus,
    side_bar_width: states.initial?.nodes?.sidebar?.rect?.width ?? null,
    versions,
    live_menus: liveMenus,
    live_keybindings: liveKeybindings,
    live_keybinding_count: Array.isArray(liveKeybindings) ? liveKeybindings.length : 0,
  };
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const res = await dumpDomBoxes();
  console.log(JSON.stringify(res, null, 2));
}
