#!/usr/bin/env node
/**
 * Full-window 1280x800 live Electron golden recorder for DRS-352 (`60 steps x 3 modes = 180 frames`).
 *
 * Reuses `loadPlaywright()` and `readVscodeMetadata()` from `scripts/ref-dump/common.mjs`
 * WITHOUT modifying `common.mjs` or `specs/vscode-1.151.1-ref/manifest.json`.
 * Strictly forbids `open`, `osascript`, and `BrowserWindow.focus()`.
 * Captures sRGB 1x `1280x800` PNGs + tight `glyph_boxes` (up to 5000, shadow-root piercing,
 * line-level Monaco & xterm rows, Seti file icons) + SHA-256 manifest under:
 *   - specs/ui-pairs/golden/fullwindow/<mode>/<frame_id>.png
 *   - specs/ui-pairs/golden/fullwindow/manifest.json
 *
 * Never hand-edit generated golden PNGs or manifest JSON.
 */

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  DEFAULT_VSCODE_BIN,
  REPO_ROOT,
  VIEWPORT_H,
  VIEWPORT_W,
  loadPlaywright,
  readVscodeMetadata,
  sha256Buffer,
  writeJson,
} from "./ref-dump/common.mjs";

const STEPS_PATH = path.join(REPO_ROOT, "specs", "ui-steps", "fullwindow.steps.json");
const OUT_ROOT = path.join(REPO_ROOT, "specs", "ui-pairs", "golden", "fullwindow");
const MANIFEST_PATH = path.join(OUT_ROOT, "manifest.json");
const VSIX_FIXTURES_DIR = path.join(REPO_ROOT, "specs", "ui-pairs", "fixtures", "vsix");
const DEFAULT_VSCODE_CLI =
  process.env.VSCODE_CLI_BIN ||
  path.join(path.dirname(DEFAULT_VSCODE_BIN), "..", "Resources", "app", "bin", "code");

function preinstallVsixFixtures(userData, extDir) {
  if (!fs.existsSync(VSIX_FIXTURES_DIR)) return 0;
  const vsixFiles = fs
    .readdirSync(VSIX_FIXTURES_DIR)
    .filter((f) => f.endsWith(".vsix"))
    .sort()
    .map((f) => path.join(VSIX_FIXTURES_DIR, f));
  if (vsixFiles.length === 0) return 0;
  const cli = fs.existsSync(DEFAULT_VSCODE_CLI) ? DEFAULT_VSCODE_CLI : DEFAULT_VSCODE_BIN;
  for (const vsix of vsixFiles) {
    execFileSync(
      cli,
      [
        `--user-data-dir=${userData}`,
        `--extensions-dir=${extDir}`,
        `--install-extension=${vsix}`,
        "--force",
      ],
      { stdio: "pipe" }
    );
  }
  return vsixFiles.length;
}

const MODE_DEFS = {
  dark_2026_modern: { colorTheme: "Dark 2026", modernUI: true, density: "default" },
  light_2026_modern: { colorTheme: "Light 2026", modernUI: true, density: "default" },
  dark_modern_classic: { colorTheme: "Dark Modern", modernUI: false, density: "default" },
};

const FIXTURE_FILES = {
  "src/app.ts": [
    "export interface Greeting {",
    "  name: string;",
    "  count: number;",
    "}",
    "",
    "export function greet(g: Greeting): string {",
    "  const message = `Hello, ${g.name}!`;",
    "  return message;",
    "}",
    "",
    "export function greetAll(items: Greeting[]): string[] {",
    "  return items.map((item) => greet(item));",
    "}",
    "",
  ].join("\n"),
  "src/lib.rs": [
    "pub fn add(a: i32, b: i32) -> i32 {",
    "    a + b",
    "}",
    "",
  ].join("\n"),
  "README.md": [
    "# rscode Full-Window Fixture",
    "",
    "Deterministic workspace for 1280x800 live-Electron vs rscode pixel-check.",
    "",
  ].join("\n"),
  ".vscode/settings.json":
    JSON.stringify({ "editor.fontSize": 13, "editor.tabSize": 4 }, null, 2) + "\n",
};
for (let i = 1; i <= 12; i++) {
  const idx = String(i).padStart(2, "0");
  FIXTURE_FILES[`src/modules/mod_${idx}.ts`] = `export const mod${idx} = ${i};\n`;
}
const MODIFIED_FILES = {
  "src/lib.rs": [
    "pub fn add(a: i32, b: i32) -> i32 {",
    "    a.saturating_add(b)",
    "}",
    "",
  ].join("\n"),
};

function parsePngDims(buf) {
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  if (buf.length < 24 || !buf.subarray(0, 8).equals(sig)) {
    throw new Error("Invalid PNG buffer");
  }
  return { width: buf.readUInt32BE(16), height: buf.readUInt32BE(20) };
}

function rgbToHex(cssColor) {
  const m = String(cssColor || "").match(/rgba?\((\d+),\s*(\d+),\s*(\d+)/);
  if (!m) return "#FFFFFF";
  const hex = (n) => Math.max(0, Math.min(255, Number(n))).toString(16).padStart(2, "0").toUpperCase();
  return `#${hex(m[1])}${hex(m[2])}${hex(m[3])}`;
}

function createFullWindowFixture(wsDir) {
  for (const [rel, body] of Object.entries(FIXTURE_FILES)) {
    const dst = path.join(wsDir, rel);
    fs.mkdirSync(path.dirname(dst), { recursive: true });
    fs.writeFileSync(dst, body, "utf8");
  }
  try {
    execFileSync("git", ["init", "-q"], { cwd: wsDir, stdio: "ignore" });
    execFileSync("git", ["config", "user.email", "test@rscode.local"], { cwd: wsDir, stdio: "ignore" });
    execFileSync("git", ["config", "user.name", "rscode"], { cwd: wsDir, stdio: "ignore" });
    execFileSync("git", ["add", "."], { cwd: wsDir, stdio: "ignore" });
    execFileSync("git", ["commit", "-q", "-m", "fixture"], { cwd: wsDir, stdio: "ignore" });
  } catch {
    // non-fatal if git missing
  }
  for (const [rel, body] of Object.entries(MODIFIED_FILES)) {
    fs.writeFileSync(path.join(wsDir, rel), body, "utf8");
  }
}

async function launchVscodeMode(playwright, modeId, modeCfg) {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "rscode-fw-"));
  const userData = path.join(tmp, "user-data");
  const extDir = path.join(tmp, "extensions");
  const wsDir = path.join(tmp, "workspace");
  fs.mkdirSync(path.join(userData, "User"), { recursive: true });
  fs.mkdirSync(extDir, { recursive: true });
  createFullWindowFixture(wsDir);
  preinstallVsixFixtures(userData, extDir);

  fs.writeFileSync(
    path.join(userData, "User", "settings.json"),
    JSON.stringify(
      {
        "window.titleBarStyle": "custom",
        "window.menuStyle": "custom",
        "window.menuBarVisibility": "toggle",
        "window.commandCenter": true,
        "window.density.layout": modeCfg.density,
        "workbench.startupEditor": "none",
        "telemetry.telemetryLevel": "off",
        "security.workspace.trust.enabled": false,
        "update.mode": "none",
        "chat.disableAIFeatures": true,
        "workbench.secondarySideBar.defaultVisibility": "hidden",
        "workbench.experimental.modernUI": modeCfg.modernUI,
        "workbench.colorTheme": modeCfg.colorTheme,
        "workbench.tips.enabled": false,
        "workbench.enableExperiments": false,
        "extensions.ignoreRecommendations": true,
        "extensions.autoCheckUpdates": false,
        "git.openRepositoryInParentFolders": "never",
        "breadcrumbs.enabled": true,
        "editor.accessibilitySupport": "off",
        "editor.minimap.enabled": false,
        "editor.hover.delay": 50,
        "editor.fontSize": 13,
        "editor.tabSize": 4,
        "editor.cursorBlinking": "solid",
        "editor.occurrencesHighlight": "off",
        "editor.selectionHighlight": false,
        "editor.renderLineHighlight": "all",
        "terminal.integrated.tabs.enabled": true,
        "terminal.integrated.tabs.showActiveTerminal": "always",
        "terminal.integrated.shellIntegration.enabled": false,
        "terminal.integrated.gpuAcceleration": "off",
        "terminal.integrated.profiles.osx": {
          "rscode-det": { "path": "/bin/sh", "args": ["-i"] },
        },
        "terminal.integrated.defaultProfile.osx": "rscode-det",
      },
      null,
      2
    )
  );

  // Strip host shell rc noise for deterministic `/bin/sh -i` prompt.
  const launchEnv = {
    ...process.env,
    PS1: "$ ",
    PROMPT_COMMAND: "",
    ENV: "",
    ZDOTDIR: tmp,
  };

  const app = await playwright._electron.launch({
    executablePath: DEFAULT_VSCODE_BIN,
    args: [
      `--user-data-dir=${userData}`,
      `--extensions-dir=${extDir}`,
      "--locale=en-US",
      "--disable-workspace-trust",
      "--skip-welcome",
      "--skip-release-notes",
      "--force-device-scale-factor=1",
      "--force-color-profile=srgb",
      wsDir,
    ],
    env: launchEnv,
    timeout: 30000,
  });

  const win = await app.firstWindow({ timeout: 30000 });
  await win.waitForSelector(".part.titlebar", { timeout: 30000 });

  await app.evaluate(
    ({ BrowserWindow }, dims) => {
      const w = BrowserWindow.getAllWindows()[0];
      if (w) {
        const b = w.getBounds();
        w.setBounds({ x: Math.round(b.x), y: Math.round(b.y), width: dims.w, height: dims.h });
        w.setContentSize(dims.w, dims.h);
      }
    },
    { w: VIEWPORT_W, h: VIEWPORT_H }
  );

  await win.waitForTimeout(2200);
  await win.keyboard.press("Escape");
  await win.waitForTimeout(150);

  return {
    app,
    win,
    tmp,
    wsDir,
    async close() {
      try {
        await app.close();
      } catch {
        // ignore close error
      }
      fs.rmSync(tmp, { recursive: true, force: true });
    },
  };
}

async function openCommandPalette(win, text) {
  await win.keyboard.press("Escape");
  await win.waitForTimeout(80);
  const cc = win.locator(".command-center-quick-pick").first();
  if (await cc.count()) {
    await cc.click({ force: true, timeout: 5000 }).catch(() => {});
  } else {
    await win.keyboard.press("Meta+Shift+P");
  }
  await win.waitForSelector(".quick-input-widget", { timeout: 6000 }).catch(() => {});
  await win.waitForTimeout(120);
  if (text) {
    await win.keyboard.type(text);
    await win.waitForTimeout(220);
  }
}

async function ensurePanelVisible(win, wantVisible) {
  const isVisible = await win.evaluate(() => {
    const p = document.querySelector(".part.panel");
    return !!p && p.getBoundingClientRect().height > 20;
  });
  if (isVisible !== wantVisible) {
    await win.keyboard.press("Meta+J");
    await win.waitForTimeout(260);
  }
}

async function runCommandByLabel(win, label) {
  if (label === "Explorer: Expand Outline") {
    await clickActivityView(win, "Explorer");
    await togglePaneHeader(win, "Outline", true);
    return;
  }
  if (label === "Explorer: Collapse Outline") {
    await togglePaneHeader(win, "Outline", false);
    return;
  }
  if (label === "Explorer: Expand Timeline") {
    await clickActivityView(win, "Explorer");
    await togglePaneHeader(win, "Timeline", true);
    return;
  }
  if (label === "Explorer: Collapse Timeline") {
    await togglePaneHeader(win, "Timeline", false);
    return;
  }
  if (label === "Search: Toggle Replace") {
    await clickActivityView(win, "Search");
    await win.evaluate(() => {
      const btn = document.querySelector(".search-widget .toggle-replace-button");
      if (btn) btn.click();
    });
    await win.waitForTimeout(180);
    return;
  }
  if (label === "Search: Toggle Query Details") {
    await clickActivityView(win, "Search");
    await win.evaluate(() => {
      const btn = document.querySelector(".search-view .query-details .more, .search-view .toggle-details-button");
      if (btn) btn.click();
    });
    await win.waitForTimeout(180);
    return;
  }
  if (label === "View: Toggle Panel") {
    await ensurePanelVisible(win, false);
    return;
  }
  if (label === "Notifications: Push Demo") {
    return;
  }
  if (label === "Find") {
    await win.keyboard.press("Meta+F");
    await win.waitForTimeout(200);
    return;
  }
  if (label === "Preferences: Open Keyboard Shortcuts") {
    await ensurePanelVisible(win, false);
    await win.keyboard.press("Meta+K");
    await win.waitForTimeout(80);
    await win.keyboard.press("Meta+S");
    await win.waitForSelector(".keybindings-body .monaco-list-row", { timeout: 6000 }).catch(() => {});
    await win.waitForTimeout(250);
    return;
  }
  if (label === "Preferences: Define Keybinding") {
    await ensurePanelVisible(win, false);
    await win.keyboard.press("Meta+K");
    await win.waitForTimeout(80);
    await win.keyboard.press("Meta+S");
    await win.waitForSelector(".keybindings-body .monaco-list-row", { timeout: 6000 }).catch(() => {});
    await win.waitForTimeout(250);
    const row = win.locator(".keybindings-body .monaco-list-row").first();
    if (await row.count()) {
      await row.click();
      await win.waitForTimeout(120);
      await win.keyboard.press("Enter");
      await win.waitForSelector(".defineKeybindingWidget", { timeout: 4000 }).catch(() => {});
      await win.waitForTimeout(200);
    }
    const modalVisible = await win.evaluate(() => {
      const w = document.querySelector(".defineKeybindingWidget");
      return !!w && w.getBoundingClientRect().height > 20;
    });
    if (!modalVisible) {
      console.warn("[fullwindow] WARN: .defineKeybindingWidget not visible for fw_40!");
    }
    return;
  }
  if (label === "View: Toggle Primary Side Bar Visibility") {
    await win.keyboard.press("Meta+B");
    await win.waitForTimeout(200);
    return;
  }
  await openCommandPalette(win, `>${label}`);
  await win.keyboard.press("Enter");
  await win.waitForTimeout(320);
}

async function togglePaneHeader(win, title, expand) {
  await win.evaluate(({ title: t, expand: ex }) => {
    const headers = [...document.querySelectorAll(".part.sidebar .pane-header")];
    const h = headers.find((el) => (el.getAttribute("aria-label") || el.textContent || "").includes(t));
    if (!h) return;
    const isExp = h.getAttribute("aria-expanded") === "true";
    if (isExp !== ex) h.click();
  }, { title, expand });
  await win.waitForTimeout(200);
}

async function clickActivityView(win, label) {
  const isChecked = await win.evaluate((lbl) => {
    const items = [...document.querySelectorAll(".part.activitybar .action-item")];
    const match = items.find((item) => {
      const a = item.querySelector("a[aria-label]");
      return a && (a.getAttribute("aria-label") || "").includes(lbl);
    });
    const sb = document.querySelector(".part.sidebar");
    const visible = sb ? sb.getBoundingClientRect().width > 10 : false;
    return visible && !!match && match.classList.contains("checked");
  }, label);
  if (isChecked) return;
  const pos = await win.evaluate((lbl) => {
    const items = [...document.querySelectorAll(".part.activitybar .action-item")];
    const match = items.find((item) => {
      const a = item.querySelector("a[aria-label]");
      return a && (a.getAttribute("aria-label") || "").includes(lbl);
    });
    if (!match) return null;
    const r = match.getBoundingClientRect();
    return { x: r.x + r.width * 0.5, y: r.y + r.height * 0.5 };
  }, label);
  if (pos) {
    await win.mouse.click(pos.x, pos.y);
    await win.waitForTimeout(350);
  }
}

async function openFile(win, relFile) {
  const base = path.basename(relFile);
  await openCommandPalette(win, base);
  await win.keyboard.press("Enter");
  await win.waitForTimeout(280);
}

async function expandExplorerFolder(win, name) {
  await clickActivityView(win, "Explorer");
  const pos = await win.evaluate((folderName) => {
    const rows = [...document.querySelectorAll(".explorer-folders-view .monaco-list-row")];
    const row = rows.find((r) => (r.getAttribute("aria-label") || "").split(",")[0].trim() === folderName);
    if (!row) return null;
    if (row.getAttribute("aria-expanded") === "true") return { already: true };
    const b = row.getBoundingClientRect();
    return { already: false, x: b.x + b.width * 0.5, y: b.y + b.height * 0.5 };
  }, name);
  if (pos && !pos.already) {
    await win.mouse.click(pos.x, pos.y);
    await win.waitForTimeout(220);
  }
}

async function resolveTargetPos(win, target) {
  if (!target) return { x: 640, y: 400 };
  if (target.kind === "point") {
    return { x: target.x ?? 640, y: target.y ?? 786 };
  }
  const semantic = target.semantic || "";
  const ox = target.offset_x || 0;
  const oy = target.offset_y || 0;
  const textMatch = target.text_match || "";

  const pos = await win.evaluate(({ semantic: sem, ox: dx, oy: dy, textMatch: tm, selector }) => {
    const rectCenter = (el, ax = 0.5, ay = 0.5) => {
      if (!el) return null;
      const r = el.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0) return null;
      return { x: r.x + r.width * ax + dx, y: r.y + r.height * ay + dy };
    };
    const findMenuDeep = (root) => {
      if (!root) return null;
      const m = root.querySelector(".monaco-menu");
      if (m && m.getBoundingClientRect().height > 0) return m;
      for (const h of root.querySelectorAll(".shadow-root-host")) {
        if (h.shadowRoot) {
          const inner = findMenuDeep(h.shadowRoot);
          if (inner) return inner;
        }
      }
      return null;
    };
    if (sem === "statusbar.blank") return rectCenter(document.querySelector(".part.statusbar"), 0.5, 0.5);
    if (sem === "statusbar.indentation") {
      const el = [...document.querySelectorAll(".part.statusbar .statusbar-item")].find((e) => (e.textContent || "").includes("Spaces:"));
      return rectCenter(el);
    }
    if (sem === "titlebar.blank") return rectCenter(document.querySelector(".part.titlebar"), 0.85, 0.5);
    if (sem === "titlebar.command_center") return rectCenter(document.querySelector(".command-center-quick-pick"));
    if (sem === "titlebar.layout_toggle_primary") {
      return rectCenter(document.querySelector(".codicon-layout-sidebar-left, .codicon-layout-sidebar-left-off"));
    }
    if (sem === "activitybar.explorer") {
      return rectCenter(document.querySelector('.part.activitybar .action-item a[aria-label*="Explorer"]'));
    }
    if (sem === "activitybar.blank") return rectCenter(document.querySelector(".part.activitybar"), 0.5, 0.82);
    if (sem.startsWith("explorer.row:")) {
      const raw = sem.slice("explorer.row:".length);
      const base = raw.split("/").pop();
      const row = [...document.querySelectorAll(".explorer-folders-view .monaco-list-row")].find((r) => (r.getAttribute("aria-label") || "").includes(base));
      return rectCenter(row, 0.4, 0.5);
    }
    if (sem === "explorer.blank") {
      const el = document.querySelector(".explorer-folders-view");
      return rectCenter(el, 0.35, 0.85);
    }
    if (sem === "scm.title_more") {
      return rectCenter(document.querySelector(".part.sidebar .title-actions .codicon-more"));
    }
    if (sem.startsWith("scm.row:")) {
      const row = [...document.querySelectorAll(".scm-view .monaco-list-row, .part.sidebar .monaco-list-row")].find((r) => (r.getAttribute("aria-label") || "").includes("lib.rs"));
      return rectCenter(row, 0.4, 0.5);
    }
    if (sem === "search.input") return rectCenter(document.querySelector(".search-widget textarea"));
    if (sem === "extensions.filter") return rectCenter(document.querySelector(".extensions-search-actions-container .codicon-extensions-filter, .extensions-search-actions .codicon-filter, .suggest-input-container .codicon-filter"));
    if (sem === "extensions.card_gear") return rectCenter(document.querySelector(".extension-list-item .codicon-extensions-manage, .extension-list-item .codicon-gear"));
    if (sem === "terminal.split_sash" || sem === "terminal.split_sash_dragged") {
      const sash = document.querySelector(".part.panel .monaco-sash.vertical:not(.disabled)");
      return rectCenter(sash, 0.5, 0.5);
    }
    if (sem === "terminal.canvas") return rectCenter(document.querySelector(".xterm-screen"), 0.3, 0.3);
    if (sem === "panel.header") return rectCenter(document.querySelector(".part.panel .composite.title"), 0.7, 0.5);
    if (sem === "editor.canvas") {
      const ed = document.querySelector(".part.editor .monaco-editor .view-lines");
      if (ed) {
        const r = ed.getBoundingClientRect();
        return { x: r.x + Math.max(80, dx), y: r.y + Math.max(40, dy) };
      }
    }
    if (sem === "find.toggle_replace") return rectCenter(document.querySelector(".find-widget .codicon-chevron-right, .find-widget .codicon-chevron-down"));
    if (sem === "find.toggle_match_case") return rectCenter(document.querySelector(".find-widget .codicon-case-sensitive"));
    if (sem === "settings.search") return rectCenter(document.querySelector(".settings-editor .search-container input, .settings-header textarea"));
    if (sem.startsWith("breadcrumb.segment:")) {
      const idx = parseInt(sem.split(":")[1] || "1", 10);
      const items = [...document.querySelectorAll(".monaco-breadcrumb-item")];
      return rectCenter(items[Math.min(idx, Math.max(0, items.length - 1))]);
    }
    if (sem.startsWith("tab:")) {
      const name = sem.slice(4);
      const tab = [...document.querySelectorAll(".part.editor .tab")].find((t) => (t.getAttribute("aria-label") || t.textContent || "").includes(name));
      return rectCenter(tab);
    }
    if (sem.startsWith("menu.item:")) {
      const m = findMenuDeep(document);
      if (m) {
        const items = [...m.querySelectorAll(".action-item")].filter((e) => e.getBoundingClientRect().height > 0);
        const match = tm ? items.find((e) => (e.textContent || "").includes(tm)) : items[0];
        return rectCenter(match);
      }
    }
    if (selector) return rectCenter(document.querySelector(selector));
    return null;
  }, { semantic, ox, oy, textMatch, selector: target.selector || "" });

  return pos || { x: 640, y: 400 };
}

/**
 * Extracts tight glyph/icon/keycap boxes across BOTH light DOM and `.shadow-root-host` shadow DOMs:
 * - Cap raised to 5000.
 * - Line-level `text` boxes for `.view-lines .view-line` and `.xterm-rows > div` (avoids span fragmentation).
 * - Includes `.monaco-icon-label` file-icon `::before` pseudo-element regions alongside `.codicon`.
 */
async function collectGlyphBoxes(win) {
  return await win.evaluate(() => {
    const out = [];
    const seen = new Set();
    const clampAdd = (kind, text, r, fgCss, fontWeight) => {
      if (out.length >= 5000) return;
      if (!r || r.width < 2 || r.height < 2) return;
      if (r.right < 0 || r.bottom < 0 || r.left > 1280 || r.top > 800) return;
      const x = Math.max(0, Math.round(r.x * 100) / 100);
      const y = Math.max(0, Math.round(r.y * 100) / 100);
      const w = Math.min(1280 - x, Math.round(r.width * 100) / 100);
      const h = Math.min(800 - y, Math.round(r.height * 100) / 100);
      if (w < 2 || h < 2) return;
      const key = `${kind}:${Math.round(x)}:${Math.round(y)}:${Math.round(w)}:${Math.round(h)}`;
      if (seen.has(key)) return;
      seen.add(key);
      out.push({
        kind,
        text: String(text || "").slice(0, 80),
        local_rect: { x, y, width: w, height: h },
        fg_color: fgCss || "rgb(255, 255, 255)",
        font_weight: String(fontWeight || "400"),
      });
    };

    const visitRoot = (root) => {
      // 1. Line-level editor & terminal text boxes.
      for (const el of root.querySelectorAll(".view-lines .view-line, .xterm-rows > div")) {
        const txt = (el.textContent || "").trim();
        if (!txt) continue;
        const cs = getComputedStyle(el);
        if (cs.visibility === "hidden" || cs.display === "none") continue;
        clampAdd("text", txt, el.getBoundingClientRect(), cs.color, cs.fontWeight);
      }

      // 2. Non-editor / non-terminal text nodes (skipping already-emitted code/term lines).
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
      let node;
      while ((node = walker.nextNode())) {
        const txt = (node.nodeValue || "").trim();
        if (!txt) continue;
        const parent = node.parentElement;
        if (!parent) continue;
        if (parent.closest(".view-lines, .xterm-rows")) continue;
        const cs = getComputedStyle(parent);
        if (cs.visibility === "hidden" || cs.display === "none" || Number(cs.opacity) === 0) continue;
        const range = document.createRange();
        range.selectNodeContents(node);
        const rect = range.getBoundingClientRect();
        if (rect.width >= 2 && rect.height >= 2) {
          const isKeycap = parent.classList.contains("monaco-keybinding-key");
          clampAdd(isKeycap ? "keycap" : "text", txt, rect, cs.color, cs.fontWeight);
        }
      }

      // 3. Codicons.
      for (const el of root.querySelectorAll(".codicon")) {
        const cs = getComputedStyle(el);
        if (cs.visibility === "hidden" || cs.display === "none" || Number(cs.opacity) === 0) continue;
        clampAdd("icon", el.className.slice(0, 32), el.getBoundingClientRect(), cs.color, cs.fontWeight);
      }

      // 4. Seti / file-icon `.monaco-icon-label` leading 20px icon slot.
      for (const el of root.querySelectorAll(".monaco-icon-label")) {
        const cs = getComputedStyle(el);
        if (cs.visibility === "hidden" || cs.display === "none" || Number(cs.opacity) === 0) continue;
        const r = el.getBoundingClientRect();
        if (r.width >= 16 && r.height >= 14) {
          clampAdd("icon", "seti-icon", { x: r.x, y: r.y, width: 20, height: r.height, right: r.x + 20, bottom: r.y + r.height, left: r.x, top: r.y }, cs.color, cs.fontWeight);
        }
      }

      // 5. Pierce shadow roots (e.g. EditorContext menu).
      for (const host of root.querySelectorAll(".shadow-root-host")) {
        if (host.shadowRoot) visitRoot(host.shadowRoot);
      }
    };

    visitRoot(document.body);
    return out;
  });
}

async function execStep(win, step) {
  switch (step.action) {
    case "open_file":
      await openFile(win, step.file);
      break;
    case "ensure_activity_view":
      await clickActivityView(win, step.label);
      if (step.label === "Extensions") {
        await win.waitForSelector(".extension-list-item", { timeout: 6000 }).catch(() => {});
        await win.waitForTimeout(450);
      }
      break;
    case "expand_explorer_folder":
      await expandExplorerFolder(win, step.name);
      break;
    case "run_command":
      await runCommandByLabel(win, step.command);
      break;
    case "click": {
      const p = await resolveTargetPos(win, step.target);
      await win.mouse.click(p.x, p.y);
      await win.waitForTimeout(160);
      break;
    }
    case "right_click": {
      const p = await resolveTargetPos(win, step.target);
      await win.mouse.click(p.x, p.y, { button: "right" });
      await win.waitForTimeout(200);
      break;
    }
    case "move_to": {
      const p = await resolveTargetPos(win, step.target);
      await win.mouse.move(p.x, p.y, { steps: 6 });
      await win.waitForTimeout(80);
      break;
    }
    case "mouse_down": {
      const p = await resolveTargetPos(win, step.target);
      await win.mouse.move(p.x, p.y);
      await win.mouse.down();
      await win.waitForTimeout(80);
      break;
    }
    case "mouse_up": {
      const p = await resolveTargetPos(win, step.target);
      await win.mouse.up();
      await win.waitForTimeout(120);
      break;
    }
    case "type_text":
      await win.keyboard.type(step.text || "");
      await win.waitForTimeout(180);
      break;
    case "key_press":
      await win.keyboard.press(step.key || "Escape");
      await win.waitForTimeout(150);
      break;
    case "hover_dwell_ms":
      await win.waitForTimeout(Math.min(1200, step.ms || 150));
      break;
    case "capture_full_window":
      break;
    default:
      break;
  }
}

async function main() {
  const onlyModesArg = process.argv.find((a) => a.startsWith("--modes="));
  const onlyFrameArg = process.argv.find((a) => a.startsWith("--only-frame="));
  const onlyFrame = onlyFrameArg ? onlyFrameArg.slice("--only-frame=".length).trim() : null;
  const suite = JSON.parse(fs.readFileSync(STEPS_PATH, "utf8"));
  const modes = onlyModesArg
    ? onlyModesArg.slice("--modes=".length).split(",").filter(Boolean)
    : suite.modes;

  const playwright = loadPlaywright();
  const meta = readVscodeMetadata();
  const manifest =
    onlyFrame && fs.existsSync(MANIFEST_PATH)
      ? JSON.parse(fs.readFileSync(MANIFEST_PATH, "utf8"))
      : {
          schema_version: 1,
          suite: suite.suite,
          viewport: [VIEWPORT_W, VIEWPORT_H],
          vscode_version: meta.vscode_version,
          vscode_commit: meta.commit,
          captured_at: new Date().toISOString(),
          modes: {},
        };

  for (const modeId of modes) {
    const modeCfg = MODE_DEFS[modeId];
    if (!modeCfg) throw new Error(`Unknown mode: ${modeId}`);
    const modeDir = path.join(OUT_ROOT, modeId);
    fs.mkdirSync(modeDir, { recursive: true });
    console.log(`[fullwindow] Launching VS Code ${meta.vscode_version} for mode=${modeId} ...`);
    const sess = await launchVscodeMode(playwright, modeId, modeCfg);
    const framesOut = onlyFrame && manifest.modes[modeId]?.frames ? { ...manifest.modes[modeId].frames } : {};
    try {
      for (const s of suite.setup || []) {
        await execStep(sess.win, s);
      }
      let idx = 0;
      const targetFrames = onlyFrame
        ? suite.frames.filter((f) => f.frame_id === onlyFrame)
        : suite.frames;
      if (onlyFrame && targetFrames.length === 0) {
        throw new Error(`Frame not found in fullwindow.steps.json: ${onlyFrame}`);
      }
      for (const f of targetFrames) {
        idx++;
        // Guarantee Extensions viewlet + 300ms settle when recapturing fw_20/fw_21 standalone.
        if (onlyFrame && (f.frame_id === "fw_20_extensions_filter_menu" || f.frame_id === "fw_21_extensions_card_gear_menu")) {
          await execStep(sess.win, { action: "ensure_activity_view", label: "Extensions" });
          await execStep(sess.win, { action: "hover_dwell_ms", ms: 300 });
        }
        // Guarantee bottom panel is closed before editor-only frames fw_33..fw_60.
        if (f.frame_id === "fw_33_editor_tab_readme" || f.frame_id === "fw_37_editor_settings_gui" || f.frame_id === "fw_40_editor_keybindings_modal") {
          await ensurePanelVisible(sess.win, false);
        }
        for (const s of f.steps || []) {
          await execStep(sess.win, s);
        }
        const pngBuf = await sess.win.screenshot({
          type: "png",
          animations: "disabled",
          timeout: 15000,
        });
        const dims = parsePngDims(pngBuf);
        if (dims.width !== VIEWPORT_W || dims.height !== VIEWPORT_H) {
          throw new Error(
            `${modeId}/${f.frame_id}: expected ${VIEWPORT_W}x${VIEWPORT_H}, got ${dims.width}x${dims.height}`
          );
        }
        const rawBoxes = await collectGlyphBoxes(sess.win);
        const glyphBoxes = rawBoxes.map((b) => ({
          kind: b.kind,
          text: b.text,
          local_rect: b.local_rect,
          fg_hex: rgbToHex(b.fg_color),
          font_weight: b.font_weight,
        }));
        const outFile = path.join(modeDir, `${f.frame_id}.png`);
        fs.writeFileSync(outFile, pngBuf);
        framesOut[f.frame_id] = {
          path: path.relative(REPO_ROOT, outFile).replace(/\\/g, "/"),
          sha256: sha256Buffer(pngBuf),
          width: dims.width,
          height: dims.height,
          glyph_boxes: glyphBoxes,
        };
        if (idx % 10 === 0 || idx === targetFrames.length) {
          console.log(`[fullwindow]   ${modeId}: ${idx}/${targetFrames.length} (${f.frame_id}, boxes=${glyphBoxes.length})`);
        }
        for (const s of f.teardown || []) {
          await execStep(sess.win, s);
        }
      }
      console.log(`[fullwindow] Captured ${targetFrames.length} frame(s) for mode=${modeId} (total=${Object.keys(framesOut).length})`);
    } finally {
      await sess.close();
    }
    manifest.modes[modeId] = {
      color_theme: modeCfg.colorTheme,
      modern_ui: modeCfg.modernUI,
      frame_count: Object.keys(framesOut).length,
      frames: framesOut,
    };
  }

  writeJson(MANIFEST_PATH, manifest);
  const totalFrames = Object.values(manifest.modes).reduce((n, m) => n + m.frame_count, 0);
  console.log(`[fullwindow] Done: ${totalFrames} frames -> ${MANIFEST_PATH}`);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
