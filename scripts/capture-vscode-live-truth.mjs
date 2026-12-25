#!/usr/bin/env node
/**
 * Live Playwright Electron DOM truth & golden-crop capture script for VS Code 1.151.1 (MIT).
 *
 * Launches isolated VS Code 1.151.1 instances across 3 modes:
 *   - dark_2026_modern     ("Dark 2026",   modernUI: true)
 *   - light_2026_modern    ("Light 2026",  modernUI: true)
 *   - dark_modern_classic  ("Dark Modern", modernUI: false)
 *
 * Measures live getBoundingClientRect() + getComputedStyle() + parent-composited sRGB swatches
 * for all 16 core UI regions, crops 3 x 16 = 48 golden reference PNGs under
 * specs/golden-crops/<mode>/<region_id>.png, and writes specs/vscode-1.151.1-live-dom.json.
 *
 * Never fabricates or hardcodes geometry/color numbers. Exits non-zero on any capture failure.
 */

import crypto from "node:crypto";
import fs from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, "..");

const DEFAULT_VSCODE_BIN =
  process.env.VSCODE_ELECTRON_BIN ||
  "/Applications/Visual Studio Code.app/Contents/MacOS/Code";
const VIEWPORT_W = 1280;
const VIEWPORT_H = 800;
const OUT_JSON = path.join(REPO_ROOT, "specs", "vscode-1.151.1-live-dom.json");
const OUT_CROPS_ROOT = path.join(REPO_ROOT, "specs", "golden-crops");

const MODES = [
  {
    id: "dark_2026_modern",
    colorTheme: "Dark 2026",
    modernUI: true,
  },
  {
    id: "light_2026_modern",
    colorTheme: "Light 2026",
    modernUI: true,
  },
  {
    id: "dark_modern_classic",
    colorTheme: "Dark Modern",
    modernUI: false,
  },
];

const REGION_IDS = [
  "titlebar_command_center_idle",
  "titlebar_command_center_hover",
  "titlebar_layout_controls",
  "activity_bar_idle_and_hover",
  "floating_context_menu_open_and_hover",
  "quick_input_command_palette",
  "explorer_tree_and_pane_headers",
  "editor_tabs_modern_and_classic",
  "editor_breadcrumbs_bar",
  "editor_find_widget",
  "panel_tab_bar_and_terminal_list",
  "search_and_extensions_sidebar_inputs",
  "status_bar_idle_and_hover",
  "keybindings_editor_rows_and_kbd",
  "notification_toast_card",
  "hover_tooltip_card",
];

function loadPlaywright() {
  const req = createRequire(import.meta.url);
  const candidates = [];
  if (process.env.PLAYWRIGHT_PATH) candidates.push(process.env.PLAYWRIGHT_PATH);
  candidates.push("playwright");
  if (process.env.NODE_PATH) {
    for (const dir of process.env.NODE_PATH.split(path.delimiter)) {
      if (dir) candidates.push(path.join(dir, "playwright"));
    }
  }
  const npxRoot = path.join(os.homedir(), ".npm", "_npx");
  if (fs.existsSync(npxRoot)) {
    const found = [];
    for (const entry of fs.readdirSync(npxRoot)) {
      const p = path.join(npxRoot, entry, "node_modules", "playwright");
      const pkg = path.join(p, "package.json");
      if (fs.existsSync(pkg)) {
        try {
          const ver = JSON.parse(fs.readFileSync(pkg, "utf8")).version || "0.0.0";
          const parts = ver.split(".").map((n) => parseInt(n, 10) || 0);
          found.push({ p, parts });
        } catch {
          found.push({ p, parts: [0, 0, 0] });
        }
      }
    }
    found.sort((a, b) =>
      b.parts[0] - a.parts[0] || b.parts[1] - a.parts[1] || b.parts[2] - a.parts[2]
    );
    for (const item of found) candidates.push(item.p);
  }
  for (const cand of candidates) {
    try {
      return req(cand);
    } catch {
      // try next candidate
    }
  }
  throw new Error(
    "Could not resolve `playwright` module. Set NODE_PATH or PLAYWRIGHT_PATH."
  );
}

function sha256Buffer(buf) {
  return crypto.createHash("sha256").update(buf).digest("hex");
}

function round2(n) {
  return Math.round(n * 100) / 100;
}

function clampClip(rect, pad = 0) {
  const x0 = Math.max(0, Math.floor(rect.x - pad));
  const y0 = Math.max(0, Math.floor(rect.y - pad));
  const x1 = Math.min(VIEWPORT_W, Math.ceil(rect.x + rect.width + pad));
  const y1 = Math.min(VIEWPORT_H, Math.ceil(rect.y + rect.height + pad));
  const width = x1 - x0;
  const height = y1 - y0;
  if (width < 1 || height < 1) {
    throw new Error(`Invalid clamped crop rect: ${JSON.stringify({ rect, pad, x0, y0, width, height })}`);
  }
  return { x: x0, y: y0, width, height };
}

function createFixtureWorkspace(wsDir) {
  fs.mkdirSync(path.join(wsDir, "src"), { recursive: true });
  fs.mkdirSync(path.join(wsDir, ".vscode"), { recursive: true });
  fs.writeFileSync(
    path.join(wsDir, "src", "app.ts"),
    [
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
    ].join("\n")
  );
  fs.writeFileSync(
    path.join(wsDir, "src", "lib.rs"),
    "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n"
  );
  fs.writeFileSync(
    path.join(wsDir, "README.md"),
    "# Fixture Workspace\n\nDeterministic workspace for VS Code live DOM capture.\n"
  );
  fs.writeFileSync(
    path.join(wsDir, ".vscode", "settings.json"),
    JSON.stringify({ "editor.fontSize": 13, "editor.tabSize": 4 }, null, 2) + "\n"
  );
  fs.writeFileSync(
    path.join(wsDir, ".vscode", "tasks.json"),
    JSON.stringify(
      {
        version: "2.0.0",
        tasks: [
          {
            label: "Echo Greeting",
            type: "shell",
            command: "echo hello",
            runOptions: { runOn: "folderOpen" },
          },
        ],
      },
      null,
      2
    ) + "\n"
  );
}

/**
 * Injected helper functions run inside the VS Code Electron renderer process.
 */
async function installRendererHelpers(win) {
  await win.evaluate(() => {
    function parseRgba(str) {
      if (!str || str === "transparent") return [0, 0, 0, 0];
      const m = str.match(/rgba?\(([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:[,\s/]+([\d.]+))?\)/);
      if (m) {
        return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] === undefined ? 1 : Number(m[4])];
      }
      const s = str.match(/color\(srgb\s+([\d.]+)\s+([\d.]+)\s+([\d.]+)(?:\s*\/\s*([\d.]+))?\)/);
      if (s) {
        return [
          Math.round(Number(s[1]) * 255),
          Math.round(Number(s[2]) * 255),
          Math.round(Number(s[3]) * 255),
          s[4] === undefined ? 1 : Number(s[4]),
        ];
      }
      return null;
    }

    function blendOver(fg, bg) {
      const a = fg[3];
      const inv = 1 - a;
      const outA = a + bg[3] * inv;
      if (outA <= 0) return [0, 0, 0, 0];
      return [
        (fg[0] * a + bg[0] * bg[3] * inv) / outA,
        (fg[1] * a + bg[1] * bg[3] * inv) / outA,
        (fg[2] * a + bg[2] * bg[3] * inv) / outA,
        outA,
      ];
    }

    function toHex(rgba) {
      const h = (v) =>
        Math.max(0, Math.min(255, Math.round(v)))
          .toString(16)
          .padStart(2, "0")
          .toUpperCase();
      return `#${h(rgba[0])}${h(rgba[1])}${h(rgba[2])}`;
    }

    function compositedBg(el, fallbackBg) {
      const chain = [];
      let cur = el;
      while (cur && cur.nodeType === 1) {
        const bg = parseRgba(getComputedStyle(cur).backgroundColor);
        if (bg && bg[3] > 0) chain.push(bg);
        cur = cur.parentElement;
      }
      let acc = fallbackBg ? [...fallbackBg] : [0, 0, 0, 1];
      for (let i = chain.length - 1; i >= 0; i--) {
        acc = blendOver(chain[i], acc);
      }
      return toHex(acc);
    }

    function compositedColor(colorStr, backdropHex) {
      const fg = parseRgba(colorStr);
      if (!fg) return null;
      const bd = [
        parseInt(backdropHex.slice(1, 3), 16),
        parseInt(backdropHex.slice(3, 5), 16),
        parseInt(backdropHex.slice(5, 7), 16),
        1,
      ];
      return toHex(blendOver(fg, bd));
    }

    function snapElement(el) {
      if (!el) return null;
      const b = el.getBoundingClientRect();
      if (b.width <= 0 || b.height <= 0) return null;
      const cs = getComputedStyle(el);
      const isDark = document.querySelector(".monaco-workbench")?.classList.contains("vs-dark");
      const fallback = isDark ? [18, 19, 20, 1] : [255, 255, 255, 1];
      const compBg = compositedBg(el, fallback);
      const compFg = compositedColor(cs.color, compBg);
      const compBorderTop = compositedColor(cs.borderTopColor, compBg);
      const compBorderBottom = compositedColor(cs.borderBottomColor, compBg);
      const compBorder = compositedColor(cs.borderColor, compBg);
      return {
        tag: el.tagName.toLowerCase(),
        class_name: typeof el.className === "string" ? el.className : "",
        rect: {
          x: Math.round(b.x * 100) / 100,
          y: Math.round(b.y * 100) / 100,
          width: Math.round(b.width * 100) / 100,
          height: Math.round(b.height * 100) / 100,
          center_x: Math.round((b.x + b.width / 2) * 100) / 100,
          center_y: Math.round((b.y + b.height / 2) * 100) / 100,
        },
        styles: {
          backgroundColor: cs.backgroundColor,
          color: cs.color,
          borderColor: cs.borderColor,
          borderTopColor: cs.borderTopColor,
          borderBottomColor: cs.borderBottomColor,
          borderTopWidth: cs.borderTopWidth,
          borderBottomWidth: cs.borderBottomWidth,
          borderLeftWidth: cs.borderLeftWidth,
          borderRightWidth: cs.borderRightWidth,
          borderRadius: cs.borderRadius,
          padding: cs.padding,
          gap: cs.gap,
          fontSize: cs.fontSize,
          fontWeight: cs.fontWeight,
        },
        swatches: {
          background_hex: compBg,
          foreground_hex: compFg,
          border_hex: compBorder,
          border_top_hex: compBorderTop,
          border_bottom_hex: compBorderBottom,
        },
      };
    }

    function snapSelector(selector) {
      return snapElement(document.querySelector(selector));
    }

    function snapFirstVisible(selector) {
      for (const el of document.querySelectorAll(selector)) {
        const s = snapElement(el);
        if (s) return s;
      }
      return null;
    }

    function unionRect(rects) {
      const valid = rects.filter(Boolean);
      if (valid.length === 0) return null;
      const x0 = Math.min(...valid.map((r) => r.x));
      const y0 = Math.min(...valid.map((r) => r.y));
      const x1 = Math.max(...valid.map((r) => r.x + r.width));
      const y1 = Math.max(...valid.map((r) => r.y + r.height));
      return {
        x: Math.round(x0 * 100) / 100,
        y: Math.round(y0 * 100) / 100,
        width: Math.round((x1 - x0) * 100) / 100,
        height: Math.round((y1 - y0) * 100) / 100,
        center_x: Math.round(((x0 + x1) / 2) * 100) / 100,
        center_y: Math.round(((y0 + y1) / 2) * 100) / 100,
      };
    }

    function readCssVars(names) {
      const cs = getComputedStyle(document.documentElement);
      const wb = document.querySelector(".monaco-workbench");
      const wbCs = wb ? getComputedStyle(wb) : cs;
      const out = {};
      for (const n of names) {
        const v = (wbCs.getPropertyValue(n) || cs.getPropertyValue(n) || "").trim();
        if (v) out[n] = v;
      }
      return out;
    }

    window.__rscodeLiveTruth = {
      snapElement,
      snapSelector,
      snapFirstVisible,
      unionRect,
      readCssVars,
      parseRgba,
      blendOver,
      toHex,
    };
  });
}

async function saveRegionCrop(win, modeId, regionId, cropRect, pad = 0) {
  const clip = clampClip(cropRect, pad);
  const relPath = `specs/golden-crops/${modeId}/${regionId}.png`;
  const absPath = path.join(REPO_ROOT, relPath);
  fs.mkdirSync(path.dirname(absPath), { recursive: true });
  const png = await win.screenshot({ clip, animations: "allow" });
  fs.writeFileSync(absPath, png);
  return {
    crop_path: relPath,
    crop_rect: clip,
    crop_sha256: sha256Buffer(png),
    crop_bytes: png.length,
  };
}

async function ensureActivityBarView(win, label) {
  const checked = await win.evaluate((lbl) => {
    const items = [...document.querySelectorAll(".part.activitybar .action-item")];
    const match = items.find((item) => {
      const a = item.querySelector("a[aria-label]");
      return a && (a.getAttribute("aria-label") || "").includes(lbl);
    });
    return match ? match.classList.contains("checked") : false;
  }, label);
  if (!checked) {
    await win.locator(`.part.activitybar .action-item a[aria-label*="${label}"]`).first().click();
    await win.waitForTimeout(450);
  }
}

async function openFileViaQuickOpen(win, filename) {
  await win.keyboard.press("Escape");
  await win.waitForTimeout(150);
  await win.locator(".command-center-quick-pick").click();
  await win.waitForSelector(".quick-input-widget", { timeout: 8000 });
  await win.keyboard.type(filename);
  await win.waitForTimeout(450);
  await win.keyboard.press("Enter");
  await win.waitForTimeout(900);
}

async function runCommand(win, label) {
  await win.keyboard.press("Escape");
  await win.waitForTimeout(150);
  await win.locator(".command-center-quick-pick").click();
  await win.waitForSelector(".quick-input-widget", { timeout: 8000 });
  await win.keyboard.type(`>${label}`);
  await win.waitForTimeout(450);
  await win.keyboard.press("Enter");
  await win.waitForTimeout(800);
}

async function captureMode(playwright, mode) {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "rc-"));
  const userData = path.join(tmp, "u");
  const extDir = path.join(tmp, "e");
  const wsDir = path.join(tmp, "w");
  fs.mkdirSync(path.join(userData, "User"), { recursive: true });
  fs.mkdirSync(extDir, { recursive: true });
  createFixtureWorkspace(wsDir);

  fs.writeFileSync(
    path.join(userData, "User", "settings.json"),
    JSON.stringify(
      {
        "window.titleBarStyle": "custom",
        "window.menuStyle": "custom",
        "window.menuBarVisibility": "toggle",
        "window.commandCenter": true,
        "workbench.startupEditor": "none",
        "telemetry.telemetryLevel": "off",
        "security.workspace.trust.enabled": false,
        "update.mode": "none",
        "chat.disableAIFeatures": true,
        "workbench.secondarySideBar.defaultVisibility": "hidden",
        "workbench.experimental.modernUI": mode.modernUI,
        "workbench.colorTheme": mode.colorTheme,
        "breadcrumbs.enabled": true,
        "terminal.integrated.tabs.enabled": true,
        "terminal.integrated.tabs.showActiveTerminal": "always",
        "editor.hover.delay": 50,
      },
      null,
      2
    )
  );

  let app;
  try {
    app = await playwright._electron.launch({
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
      env: { ...process.env },
      timeout: 30000,
    });

    const proc = app.process();
    const stderrBuf = [];
    proc?.stderr?.on("data", (d) => stderrBuf.push(d.toString()));
    proc?.on("exit", (c, s) => {
      if (c && c !== 0) {
        process.stderr.write(`[vscode:exit] code=${c} signal=${s}\n${stderrBuf.join("")}`);
      }
    });

    const win = await app.firstWindow({ timeout: 30000 });
    await win.waitForSelector(".part.titlebar", { timeout: 30000 });

    const versions = await app.evaluate(({ app: electronApp }) => ({
      vscode_version: electronApp.getVersion(),
      electron_version: process.versions.electron,
      chrome_version: process.versions.chrome,
      node_version: process.versions.node,
    }));

    await app.evaluate(({ BrowserWindow }, dims) => {
      const w = BrowserWindow.getAllWindows()[0];
      if (w) {
        const b = w.getBounds();
        w.setBounds({
          x: Math.round(b.x),
          y: Math.round(b.y),
          width: Math.round(dims.w),
          height: Math.round(dims.h),
        });
        w.setContentSize(Math.round(dims.w), Math.round(dims.h));
        if (typeof w.focus === "function") w.focus();
      }
    }, { w: VIEWPORT_W, h: VIEWPORT_H });
    await win.waitForSelector(".part.titlebar:not(.inactive)", { timeout: 8000 }).catch(() => {});
    await win.waitForTimeout(2500);
    await installRendererHelpers(win);

    const envMeta = await win.evaluate(() => ({
      inner_width: window.innerWidth,
      inner_height: window.innerHeight,
      device_pixel_ratio: window.devicePixelRatio,
      titlebar_active: !document.querySelector(".part.titlebar")?.classList.contains("inactive"),
      color_profile: "srgb",
      workbench_classes: document.querySelector(".monaco-workbench")?.className || "",
      css_vars: window.__rscodeLiveTruth.readCssVars([
        "--vscode-titleBar-activeBackground",
        "--vscode-titleBar-activeForeground",
        "--vscode-titleBar-border",
        "--vscode-commandCenter-background",
        "--vscode-commandCenter-foreground",
        "--vscode-commandCenter-activeBackground",
        "--vscode-commandCenter-activeForeground",
        "--vscode-commandCenter-border",
        "--vscode-commandCenter-activeBorder",
        "--vscode-menu-background",
        "--vscode-menu-foreground",
        "--vscode-menu-selectionBackground",
        "--vscode-menu-selectionForeground",
        "--vscode-menu-selectionBorder",
        "--vscode-menu-separatorBackground",
        "--vscode-menu-border",
        "--vscode-menubar-selectionBackground",
        "--vscode-menubar-selectionForeground",
        "--vscode-input-background",
        "--vscode-input-foreground",
        "--vscode-input-border",
        "--vscode-input-placeholderForeground",
        "--vscode-focusBorder",
        "--vscode-inputOption-activeBackground",
        "--vscode-inputOption-activeBorder",
        "--vscode-inputOption-activeForeground",
        "--vscode-button-background",
        "--vscode-button-foreground",
        "--vscode-button-hoverBackground",
        "--vscode-button-border",
        "--vscode-button-secondaryBackground",
        "--vscode-button-secondaryForeground",
        "--vscode-button-secondaryHoverBackground",
        "--vscode-toolbar-hoverBackground",
        "--vscode-toolbar-activeBackground",
        "--vscode-breadcrumb-background",
        "--vscode-breadcrumb-foreground",
        "--vscode-breadcrumb-focusForeground",
        "--vscode-breadcrumb-activeSelectionForeground",
        "--vscode-keybindingLabel-background",
        "--vscode-keybindingLabel-foreground",
        "--vscode-keybindingLabel-border",
        "--vscode-keybindingLabel-bottomBorder",
        "--vscode-editorWidget-background",
        "--vscode-editorWidget-foreground",
        "--vscode-editorWidget-border",
        "--vscode-editorHoverWidget-background",
        "--vscode-editorHoverWidget-foreground",
        "--vscode-editorHoverWidget-border",
        "--vscode-quickInput-background",
        "--vscode-quickInput-foreground",
        "--vscode-quickInputList-focusBackground",
        "--vscode-quickInputList-focusForeground",
        "--vscode-activityBar-background",
        "--vscode-activityBar-foreground",
        "--vscode-activityBar-inactiveForeground",
        "--vscode-activityBar-border",
        "--vscode-activityBar-activeBorder",
        "--vscode-sideBar-background",
        "--vscode-sideBar-foreground",
        "--vscode-sideBarSectionHeader-background",
        "--vscode-sideBarSectionHeader-foreground",
        "--vscode-sideBarSectionHeader-border",
        "--vscode-statusBar-background",
        "--vscode-statusBar-foreground",
        "--vscode-statusBar-border",
        "--vscode-statusBarItem-hoverBackground",
        "--vscode-panel-background",
        "--vscode-panel-border",
        "--vscode-panelTitle-activeForeground",
        "--vscode-panelTitle-inactiveForeground",
        "--vscode-panelTitle-activeBorder",
        "--vscode-notifications-background",
        "--vscode-notifications-foreground",
        "--vscode-notifications-border",
        "--vscode-tab-activeBackground",
        "--vscode-tab-activeForeground",
        "--vscode-tab-inactiveBackground",
        "--vscode-tab-inactiveForeground",
        "--vscode-tab-border",
        "--vscode-editorGroupHeader-tabsBackground",
        "--vscode-editor-background",
        "--vscode-editor-foreground",
        "--vscode-badge-background",
        "--vscode-badge-foreground",
        "--vscode-scrollbarSlider-background",
        "--vscode-scrollbarSlider-hoverBackground",
        "--vscode-scrollbarSlider-activeBackground",
        "--vscode-cornerRadius-small",
        "--vscode-cornerRadius-medium",
        "--vscode-cornerRadius-large",
        "--vscode-strokeThickness",
      ]),
    }));

    if (envMeta.device_pixel_ratio !== 1) {
      throw new Error(`Expected devicePixelRatio === 1, got ${envMeta.device_pixel_ratio}`);
    }
    if (envMeta.inner_width !== VIEWPORT_W || envMeta.inner_height !== VIEWPORT_H) {
      throw new Error(
        `Expected viewport ${VIEWPORT_W}x${VIEWPORT_H}, got ${envMeta.inner_width}x${envMeta.inner_height}`
      );
    }

    const regions = {};

    // 15. notification_toast_card (captured FIRST while tasks.json runOn:folderOpen toast is live)
    await win.waitForSelector(".notifications-toasts .notification-toast", { timeout: 10000 });
    await win.waitForTimeout(300);
    {
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        return {
          toast: h.snapFirstVisible(".notifications-toasts .notification-toast"),
          list_row: h.snapFirstVisible(".notifications-toasts .notification-list-item"),
          primary_button: h.snapFirstVisible(".notifications-toasts .monaco-button:not(.secondary)"),
          secondary_button: h.snapFirstVisible(".notifications-toasts .monaco-button.secondary"),
        };
      });
      if (!data.toast) throw new Error(`${mode.id}: notification_toast_card not visible`);
      const crop = await saveRegionCrop(win, mode.id, "notification_toast_card", data.toast.rect, 4);
      regions.notification_toast_card = { rect: data.toast.rect, nodes: data, ...crop };
      // Dismiss toast cleanly
      const dismissBtn = win.locator(".notifications-toasts .notification-toast .codicon-notifications-clear").first();
      if (await dismissBtn.count()) {
        await dismissBtn.click();
        await win.waitForTimeout(250);
      } else {
        await win.locator(".notifications-toasts .monaco-button", { hasText: "Disallow" }).first().click().catch(() => {});
        await win.waitForTimeout(250);
      }
    }

    // 1. titlebar_command_center_idle (park pointer on status bar for 1500ms so scrollbars/sash grip fade)
    await win.mouse.move(640, 786);
    await win.waitForTimeout(1500);
    await win.waitForSelector(".part.titlebar:not(.inactive)", { timeout: 5000 }).catch(() => {});
    {
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        return {
          titlebar: h.snapSelector(".part.titlebar"),
          titlebar_center: h.snapSelector(".titlebar-center"),
          command_center: h.snapSelector(".command-center-center"),
          command_center_quick_pick: h.snapSelector(".command-center-quick-pick"),
          nav_back: h.snapFirstVisible(".titlebar-center .codicon-arrow-left"),
          nav_forward: h.snapFirstVisible(".titlebar-center .codicon-arrow-right"),
          search_icon: h.snapFirstVisible(".command-center-quick-pick .codicon-search"),
        };
      });
      if (!data.titlebar || !data.titlebar_center || !data.command_center) {
        throw new Error(`${mode.id}: titlebar_command_center_idle missing required nodes`);
      }
      const cx = data.titlebar_center.rect.center_x;
      if (Math.abs(cx - VIEWPORT_W / 2) > 0.5) {
        throw new Error(`${mode.id}: titlebar_center.center_x=${cx} exceeds 640.0 ± 0.5`);
      }
      const crop = await saveRegionCrop(win, mode.id, "titlebar_command_center_idle", data.titlebar.rect, 0);
      regions.titlebar_command_center_idle = { rect: data.titlebar.rect, nodes: data, ...crop };
    }

    // 2. titlebar_command_center_hover
    {
      const qpRect = regions.titlebar_command_center_idle.nodes.command_center_quick_pick.rect;
      await win.mouse.move(qpRect.center_x, qpRect.center_y);
      await win.waitForTimeout(250);
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        return {
          command_center: h.snapSelector(".command-center-center"),
          command_center_quick_pick: h.snapSelector(".command-center-quick-pick"),
        };
      });
      const crop = await saveRegionCrop(win, mode.id, "titlebar_command_center_hover", data.command_center.rect, 6);
      regions.titlebar_command_center_hover = { rect: data.command_center.rect, nodes: data, ...crop };
    }

    // 3. titlebar_layout_controls
    {
      const btns = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        const items = [...document.querySelectorAll(".titlebar-right .action-label.codicon")]
          .map((el) => h.snapElement(el))
          .filter(Boolean);
        return {
          titlebar_right: h.snapSelector(".titlebar-right"),
          buttons: items,
          group_rect: h.unionRect(items.map((i) => i.rect)),
        };
      });
      if (!btns.group_rect || btns.buttons.length === 0) {
        throw new Error(`${mode.id}: titlebar_layout_controls missing`);
      }
      await win.mouse.move(btns.buttons[0].rect.center_x, btns.buttons[0].rect.center_y);
      await win.waitForTimeout(200);
      const hovered = await win.evaluate(() =>
        window.__rscodeLiveTruth.snapFirstVisible(".titlebar-right .action-label.codicon")
      );
      btns.first_button_hover = hovered;
      const crop = await saveRegionCrop(win, mode.id, "titlebar_layout_controls", btns.group_rect, 6);
      regions.titlebar_layout_controls = { rect: btns.group_rect, nodes: btns, ...crop };
    }

    // 4. activity_bar_idle_and_hover
    {
      const secondBtn = await win.evaluate(() => {
        const items = [...document.querySelectorAll(".part.activitybar .composite-bar .action-item")]
          .filter((el) => el.getBoundingClientRect().height > 0);
        const r = items[1]?.getBoundingClientRect();
        return r ? { x: r.x + r.width / 2, y: r.y + r.height / 2 } : null;
      });
      if (secondBtn) {
        await win.mouse.move(secondBtn.x, secondBtn.y);
        await win.waitForTimeout(200);
      }
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        const items = [...document.querySelectorAll(".part.activitybar .composite-bar .action-item")]
          .map((el) => h.snapElement(el))
          .filter(Boolean);
        const active = h.snapFirstVisible(".part.activitybar .composite-bar .action-item.checked");
        const activeLabel = h.snapFirstVisible(".part.activitybar .composite-bar .action-item.checked .action-label");
        return {
          activity_bar: h.snapSelector(".part.activitybar"),
          active_item: active,
          active_label: activeLabel,
          first_items: items.slice(0, 5),
        };
      });
      if (!data.activity_bar) throw new Error(`${mode.id}: activity_bar missing`);
      const cropRect = {
        x: data.activity_bar.rect.x,
        y: data.activity_bar.rect.y,
        width: data.activity_bar.rect.width,
        height: Math.min(data.activity_bar.rect.height, 260),
      };
      const crop = await saveRegionCrop(win, mode.id, "activity_bar_idle_and_hover", cropRect, 4);
      regions.activity_bar_idle_and_hover = { rect: data.activity_bar.rect, nodes: data, ...crop };
    }

    // 5. floating_context_menu_open_and_hover (Activity Bar custom menu: checked + hover + separator + submenu)
    {
      const abRect = regions.activity_bar_idle_and_hover.rect;
      await win.mouse.click(abRect.center_x, abRect.y + abRect.height - 150, { button: "right" });
      await win.waitForSelector(".monaco-menu", { timeout: 5000 });
      await win.waitForTimeout(250);
      // Hover a visible row (row index 1) to freeze hover background + foreground
      const hoverTarget = await win.evaluate(() => {
        const items = [...document.querySelectorAll(".monaco-menu .action-menu-item")]
          .filter((el) => el.getBoundingClientRect().height > 0);
        const target = items[1] || items[0];
        if (!target) return null;
        const r = target.getBoundingClientRect();
        return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
      });
      if (hoverTarget) {
        await win.mouse.move(hoverTarget.x, hoverTarget.y);
        await win.waitForTimeout(250);
      }
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        const menu = document.querySelector(".monaco-menu");
        if (!menu) return null;
        const checkedRow = [...menu.querySelectorAll(".action-menu-item")].find(
          (el) => el.getAttribute("aria-checked") === "true"
        );
        const focusedRow =
          menu.querySelector(".action-item.focused .action-menu-item") ||
          menu.querySelector(".action-menu-item:hover") ||
          menu.querySelectorAll(".action-menu-item")[1];
        const focusedLabel = focusedRow?.querySelector(".action-label");
        const focusedCheck = focusedRow?.querySelector(".menu-item-check");
        const submenuRow = [...menu.querySelectorAll(".action-menu-item")].find((el) =>
          el.querySelector(".submenu-indicator")
        );
        const submenuChevron = submenuRow?.querySelector(".submenu-indicator");
        const sep = menu.querySelector(".action-label.separator, .separator");
        const firstUnchecked = [...menu.querySelectorAll(".action-menu-item")].find(
          (el) => el !== focusedRow && el.getBoundingClientRect().height > 0
        );
        return {
          menu: h.snapElement(menu),
          checked_row: h.snapElement(checkedRow),
          checked_icon: h.snapElement(checkedRow?.querySelector(".menu-item-check")),
          hovered_row: h.snapElement(focusedRow),
          hovered_label: h.snapElement(focusedLabel),
          hovered_check: h.snapElement(focusedCheck),
          idle_row: h.snapElement(firstUnchecked),
          idle_label: h.snapElement(firstUnchecked?.querySelector(".action-label")),
          submenu_row: h.snapElement(submenuRow),
          submenu_chevron: h.snapElement(submenuChevron),
          separator: h.snapElement(sep),
        };
      });
      if (!data || !data.menu) throw new Error(`${mode.id}: floating_context_menu missing`);
      const crop = await saveRegionCrop(win, mode.id, "floating_context_menu_open_and_hover", data.menu.rect, 6);
      regions.floating_context_menu_open_and_hover = { rect: data.menu.rect, nodes: data, ...crop };
      await win.keyboard.press("Escape");
      await win.waitForTimeout(200);
    }

    // 6. quick_input_command_palette
    {
      await win.locator(".command-center-quick-pick").click();
      await win.waitForSelector(".quick-input-widget", { timeout: 6000 });
      await win.waitForTimeout(300);
      // Sample group header color before filtering (e.g., recently opened / other commands)
      const groupHeaderNode = await win.evaluate(() =>
        window.__rscodeLiveTruth.snapFirstVisible(
          ".quick-input-list .quick-input-list-separator, .quick-input-list .quick-input-list-separator-as-item"
        )
      );
      await win.keyboard.type(">View: ");
      await win.waitForTimeout(450);
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        return {
          widget: h.snapSelector(".quick-input-widget"),
          input_box: h.snapFirstVisible(".quick-input-widget .monaco-inputbox"),
          focused_row: h.snapFirstVisible(".quick-input-list .monaco-list-row.focused"),
          idle_row: h.snapFirstVisible(".quick-input-list .monaco-list-row:not(.focused)"),
          group_header: h.snapFirstVisible(
            ".quick-input-list .quick-input-list-separator, .quick-input-list .quick-input-list-separator-as-item"
          ),
          kbd: h.snapFirstVisible(".quick-input-list .monaco-keybinding-key"),
        };
      });
      if (!data.group_header && groupHeaderNode) {
        data.group_header = groupHeaderNode;
      }
      if (!data.widget) throw new Error(`${mode.id}: quick_input_command_palette missing`);
      const crop = await saveRegionCrop(win, mode.id, "quick_input_command_palette", data.widget.rect, 6);
      regions.quick_input_command_palette = { rect: data.widget.rect, nodes: data, ...crop };
      await win.keyboard.press("Escape");
      await win.waitForTimeout(200);
    }

    // Open src/app.ts so editor tabs, breadcrumbs, find widget, and context shortcut exist
    await openFileViaQuickOpen(win, "app.ts");
    await win.mouse.move(640, 786);
    await win.waitForTimeout(1500);

    // 7. explorer_tree_and_pane_headers (also expand src folder + capture OUTLINE/TIMELINE)
    {
      await ensureActivityBarView(win, "Explorer");
      await win.waitForTimeout(300);
      // Expand `src` folder if collapsed so file icon rows show
      const srcRow = win.locator(".explorer-folders-view .monaco-list-row", { hasText: "src" }).first();
      if (await srcRow.count()) {
        await srcRow.click();
        await win.waitForTimeout(350);
      }
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        const rows = [...document.querySelectorAll(".explorer-folders-view .monaco-list-row")]
          .map((el) => h.snapElement(el))
          .filter(Boolean);
        const hdrs = [...document.querySelectorAll(".part.sidebar .monaco-pane-view .pane > .pane-header")]
          .map((el) => h.snapElement(el))
          .filter(Boolean);
        const sidebar = h.snapSelector(".part.sidebar");
        return {
          sidebar,
          pane_headers: hdrs,
          tree_rows: rows.slice(0, 8),
          selected_row: h.snapFirstVisible(".explorer-folders-view .monaco-list-row.selected"),
        };
      });
      if (!data.sidebar || data.pane_headers.length === 0) {
        throw new Error(`${mode.id}: explorer_tree_and_pane_headers missing`);
      }
      const crop = await saveRegionCrop(win, mode.id, "explorer_tree_and_pane_headers", data.sidebar.rect, 0);
      regions.explorer_tree_and_pane_headers = { rect: data.sidebar.rect, nodes: data, ...crop };
    }

    // 8. editor_tabs_modern_and_classic (open a second file so both active & inactive tabs show)
    await openFileViaQuickOpen(win, "README.md");
    await openFileViaQuickOpen(win, "app.ts");
    await win.waitForTimeout(500);
    {
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        const bar = h.snapFirstVisible(".tabs-and-actions-container");
        const activeTab = h.snapFirstVisible(".tabs-container > .tab.active");
        const inactiveTab = h.snapFirstVisible(".tabs-container > .tab:not(.active)");
        const closeBtn = h.snapFirstVisible(".tabs-container > .tab.active .action-label.codicon-close");
        const actions = [...document.querySelectorAll(".editor-actions .action-label")]
          .map((el) => h.snapElement(el))
          .filter(Boolean);
        return {
          bar,
          active_tab: activeTab,
          inactive_tab: inactiveTab,
          close_button: closeBtn,
          group_actions: actions,
        };
      });
      if (!data.bar || !data.active_tab) {
        throw new Error(`${mode.id}: editor_tabs_modern_and_classic missing`);
      }
      const crop = await saveRegionCrop(win, mode.id, "editor_tabs_modern_and_classic", data.bar.rect, 2);
      regions.editor_tabs_modern_and_classic = { rect: data.bar.rect, nodes: data, ...crop };
    }

    // 9. editor_breadcrumbs_bar
    {
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        return {
          bar: h.snapFirstVisible(".breadcrumbs-control"),
          items: [...document.querySelectorAll(".breadcrumbs-control .monaco-breadcrumb-item")]
            .map((el) => h.snapElement(el))
            .filter(Boolean),
          chevron: h.snapFirstVisible(".breadcrumbs-control .codicon-chevron-right"),
        };
      });
      if (!data.bar) throw new Error(`${mode.id}: editor_breadcrumbs_bar missing`);
      const crop = await saveRegionCrop(win, mode.id, "editor_breadcrumbs_bar", data.bar.rect, 2);
      regions.editor_breadcrumbs_bar = { rect: data.bar.rect, nodes: data, ...crop };
    }

    // Also probe editor context menu keybinding style into floating_context_menu_open_and_hover.nodes
    {
      const editorPos = await win.evaluate(() => {
        const el = document.querySelector(".monaco-editor .view-lines");
        if (!el) return null;
        const r = el.getBoundingClientRect();
        return { x: r.x + 80, y: r.y + 40 };
      });
      if (editorPos) {
        await win.mouse.click(editorPos.x, editorPos.y, { button: "right" });
        await win.waitForTimeout(300);
        const kbNode = await win.evaluate(() =>
          window.__rscodeLiveTruth.snapFirstVisible(".monaco-menu .keybinding")
        );
        if (kbNode) {
          regions.floating_context_menu_open_and_hover.nodes.shortcut_label = kbNode;
        }
        await win.keyboard.press("Escape");
        await win.waitForTimeout(200);
      }
    }

    // 10. editor_find_widget
    {
      await win.locator(".monaco-editor .view-lines").first().click();
      await win.keyboard.press("Meta+f");
      await win.waitForSelector(".find-widget.visible", { timeout: 6000 });
      await win.keyboard.type("greet");
      await win.waitForTimeout(350);
      // Expand replace row too for complete find/replace widget geometry
      const toggleReplace = win.locator(".find-widget .button.toggle").first();
      if (await toggleReplace.count()) {
        await toggleReplace.click();
        await win.waitForTimeout(250);
      }
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        return {
          widget: h.snapFirstVisible(".find-widget.visible"),
          input_box: h.snapFirstVisible(".find-widget .monaco-inputbox"),
          option_toggles: [...document.querySelectorAll(".find-widget .monaco-custom-toggle")]
            .map((el) => h.snapElement(el))
            .filter(Boolean),
          matches_count: h.snapFirstVisible(".find-widget .matchesCount"),
        };
      });
      if (!data.widget) throw new Error(`${mode.id}: editor_find_widget missing`);
      const crop = await saveRegionCrop(win, mode.id, "editor_find_widget", data.widget.rect, 6);
      regions.editor_find_widget = { rect: data.widget.rect, nodes: data, ...crop };
      await win.keyboard.press("Escape");
      await win.waitForTimeout(200);
    }

    // 11. panel_tab_bar_and_terminal_list
    {
      await runCommand(win, "View: Toggle Terminal");
      await win.waitForSelector(".part.panel", { timeout: 8000 });
      await win.waitForTimeout(700);
      await runCommand(win, "Terminal: Create New Terminal");
      await win.waitForTimeout(900);
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        const panel = h.snapSelector(".part.panel");
        const title = h.snapSelector(".part.panel > .title");
        const tabs = [...document.querySelectorAll(".part.panel .composite-bar .action-item")]
          .map((el) => h.snapElement(el))
          .filter(Boolean);
        const termEntries = [...document.querySelectorAll(".terminal-tabs-entry")]
          .map((el) => h.snapElement(el))
          .filter(Boolean);
        const termList = h.snapFirstVisible(".part.panel .tabs-list");
        return {
          panel,
          title,
          tabs,
          terminal_list: termList,
          terminal_entries: termEntries.slice(0, 4),
        };
      });
      if (!data.panel || !data.title || data.tabs.length === 0) {
        throw new Error(`${mode.id}: panel_tab_bar_and_terminal_list missing`);
      }
      const cropRect = {
        x: data.panel.rect.x,
        y: data.panel.rect.y,
        width: data.panel.rect.width,
        height: Math.min(data.panel.rect.height, 140),
      };
      const crop = await saveRegionCrop(win, mode.id, "panel_tab_bar_and_terminal_list", cropRect, 2);
      regions.panel_tab_bar_and_terminal_list = { rect: data.title.rect, nodes: data, ...crop };
      // Close panel so full editor area is available for hover/keybindings
      await runCommand(win, "View: Toggle Panel");
      await win.waitForTimeout(300);
    }

    // 12. search_and_extensions_sidebar_inputs
    {
      await ensureActivityBarView(win, "Search");
      await win.waitForSelector(".search-view .monaco-inputbox", { timeout: 6000 });
      await win.waitForTimeout(350);
      const searchNodes = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        return {
          sidebar: h.snapSelector(".part.sidebar"),
          search_input_box: h.snapFirstVisible(".search-view .monaco-inputbox"),
          search_toggles: [...document.querySelectorAll(".search-view .monaco-custom-toggle")]
            .map((el) => h.snapElement(el))
            .filter(Boolean)
            .slice(0, 4),
        };
      });
      if (!searchNodes.search_input_box) {
        throw new Error(`${mode.id}: search input box missing`);
      }
      const searchCropRect = {
        x: searchNodes.sidebar.rect.x,
        y: searchNodes.sidebar.rect.y,
        width: searchNodes.sidebar.rect.width,
        height: Math.min(searchNodes.sidebar.rect.height, 220),
      };
      const crop = await saveRegionCrop(
        win,
        mode.id,
        "search_and_extensions_sidebar_inputs",
        searchCropRect,
        0
      );
      await ensureActivityBarView(win, "Extensions");
      await win.waitForSelector(".extensions-search-container", { timeout: 6000 });
      await win.waitForTimeout(350);
      const extNodes = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        return {
          extensions_search_box: h.snapFirstVisible(".extensions-search-container"),
          extensions_search_editor: h.snapFirstVisible(".extensions-search-container .monaco-editor"),
        };
      });
      regions.search_and_extensions_sidebar_inputs = {
        rect: searchNodes.search_input_box.rect,
        nodes: { ...searchNodes, ...extNodes },
        ...crop,
      };
    }

    // 13. status_bar_idle_and_hover
    {
      const sbItem = await win.evaluate(() => {
        const el = document.querySelector(".part.statusbar .statusbar-item a");
        if (!el) return null;
        const r = el.getBoundingClientRect();
        return r.width > 0 ? { x: r.x + r.width / 2, y: r.y + r.height / 2 } : null;
      });
      if (sbItem) {
        await win.mouse.move(sbItem.x, sbItem.y);
        await win.waitForTimeout(250);
      }
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        return {
          statusbar: h.snapSelector(".part.statusbar"),
          first_item: h.snapFirstVisible(".part.statusbar .statusbar-item"),
          first_item_link: h.snapFirstVisible(".part.statusbar .statusbar-item a"),
          bell_item: h.snapFirstVisible(".part.statusbar .statusbar-item .codicon-bell"),
        };
      });
      if (!data.statusbar) throw new Error(`${mode.id}: statusbar missing`);
      const crop = await saveRegionCrop(win, mode.id, "status_bar_idle_and_hover", data.statusbar.rect, 0);
      regions.status_bar_idle_and_hover = { rect: data.statusbar.rect, nodes: data, ...crop };
    }

    // 16. hover_tooltip_card (open .vscode/settings.json and hover built-in JSON schema key)
    await openFileViaQuickOpen(win, "settings.json");
    await win.waitForTimeout(900);
    {
      const tokPos = await win.evaluate(() => {
        const spans = [...document.querySelectorAll(".view-lines .view-line span")];
        const match = spans.find((s) => s.textContent && s.textContent.includes("fontSize"));
        if (!match) return null;
        const r = match.getBoundingClientRect();
        return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
      });
      if (!tokPos) throw new Error(`${mode.id}: settings.json fontSize token not found`);
      await win.mouse.move(640, 786);
      await win.waitForTimeout(250);
      await win.mouse.click(tokPos.x, tokPos.y);
      await win.mouse.move(640, 786);
      await win.waitForTimeout(350);
      await win.keyboard.press("Meta+k");
      await win.keyboard.press("Meta+i");
      await win.waitForSelector(".monaco-hover", { timeout: 8000 });
      await win.waitForTimeout(600);
      await win.waitForFunction(() => {
        const el = document.querySelector(".monaco-hover");
        if (!el) return false;
        const r = el.getBoundingClientRect();
        const cs = getComputedStyle(el);
        return (
          r.width > 0 &&
          r.height > 0 &&
          cs.display !== "none" &&
          cs.visibility !== "hidden" &&
          Number(cs.opacity) >= 0.98 &&
          (el.textContent || "").includes("font size")
        );
      }, { timeout: 6000 });
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        return {
          hover: h.snapFirstVisible(".monaco-hover"),
          content: h.snapFirstVisible(".monaco-hover .monaco-hover-content"),
          resizable: h.snapFirstVisible(".monaco-resizable-hover"),
        };
      });
      if (!data.hover) throw new Error(`${mode.id}: hover_tooltip_card missing`);
      const cropRect = data.resizable ? data.resizable.rect : data.hover.rect;
      const crop = await saveRegionCrop(win, mode.id, "hover_tooltip_card", cropRect, 6);
      regions.hover_tooltip_card = { rect: cropRect, nodes: data, ...crop };
      await win.mouse.move(10, 400);
      await win.waitForTimeout(200);
    }

    // 14. keybindings_editor_rows_and_kbd
    {
      await win.keyboard.press("Escape");
      await win.waitForTimeout(150);
      await win.keyboard.press("Meta+k");
      await win.keyboard.press("Meta+s");
      await win.waitForSelector(".keybindings-editor .monaco-list-row", { timeout: 10000 });
      await win.waitForTimeout(500);
      const data = await win.evaluate(() => {
        const h = window.__rscodeLiveTruth;
        const header = h.snapFirstVisible(".keybindings-editor .monaco-table-header");
        const firstRow = h.snapFirstVisible(".keybindings-editor .monaco-list-row");
        const kbd = h.snapFirstVisible(".keybindings-editor .monaco-keybinding-key");
        const searchBox = h.snapFirstVisible(".keybindings-editor .monaco-inputbox");
        const table = h.snapFirstVisible(".keybindings-editor .monaco-table");
        return { header, first_row: firstRow, kbd_key: kbd, search_box: searchBox, table };
      });
      if (!data.table || !data.first_row || !data.kbd_key) {
        throw new Error(`${mode.id}: keybindings_editor_rows_and_kbd missing`);
      }
      const cropRect = {
        x: data.table.rect.x,
        y: Math.max(0, data.table.rect.y - 44),
        width: Math.min(data.table.rect.width, 760),
        height: 220,
      };
      const crop = await saveRegionCrop(win, mode.id, "keybindings_editor_rows_and_kbd", cropRect, 4);
      regions.keybindings_editor_rows_and_kbd = { rect: data.first_row.rect, nodes: data, ...crop };
    }

    // Verify all 16 regions captured
    for (const id of REGION_IDS) {
      if (!regions[id]) {
        throw new Error(`${mode.id}: missing captured region ${id}`);
      }
    }

    return {
      versions,
      mode_data: {
        id: mode.id,
        color_theme: mode.colorTheme,
        modern_ui: mode.modernUI,
        color_profile: envMeta.color_profile,
        titlebar_active: envMeta.titlebar_active,
        viewport: {
          width: envMeta.inner_width,
          height: envMeta.inner_height,
          device_pixel_ratio: envMeta.device_pixel_ratio,
        },
        workbench_classes: envMeta.workbench_classes,
        css_vars: envMeta.css_vars,
        regions,
      },
    };
  } finally {
    if (app) await app.close().catch(() => {});
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

async function main() {
  const args = process.argv.slice(2);
  let modeFilter = null;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--mode" && args[i + 1]) {
      modeFilter = args[i + 1];
      i++;
    }
  }

  if (!fs.existsSync(DEFAULT_VSCODE_BIN)) {
    throw new Error(`VS Code binary not found at ${DEFAULT_VSCODE_BIN}`);
  }

  const playwright = loadPlaywright();
  const scriptBytes = fs.readFileSync(__filename);
  const scriptSha = sha256Buffer(scriptBytes);

  const selectedModes = modeFilter ? MODES.filter((m) => m.id === modeFilter) : MODES;
  if (selectedModes.length === 0) {
    throw new Error(`Unknown --mode ${modeFilter}`);
  }

  const modesOut = {};
  let versions = null;

  for (const mode of selectedModes) {
    console.log(`[capture] launching VS Code 1.151.1 for mode: ${mode.id} (${mode.colorTheme}, modernUI=${mode.modernUI})`);
    const res = await captureMode(playwright, mode);
    versions = res.versions;
    modesOut[mode.id] = res.mode_data;
    const tb = res.mode_data.regions.titlebar_command_center_idle.nodes.titlebar;
    const tbc = res.mode_data.regions.titlebar_command_center_idle.nodes.titlebar_center;
    console.log(
      `[capture] ${mode.id}: 16/16 regions OK | titlebar.h=${tb.rect.height} | titlebar_center.cx=${tbc.rect.center_x}`
    );
  }

  if (modeFilter) {
    console.log(`[capture] single-mode dry check complete (${modeFilter}); not overwriting ${OUT_JSON}`);
    return;
  }

  const doc = {
    schema_version: 2,
    capture_engine: "playwright-electron-live",
    vscode_version: versions.vscode_version,
    electron_version: versions.electron_version,
    chrome_version: versions.chrome_version,
    node_version: versions.node_version,
    script_path: "scripts/capture-vscode-live-truth.mjs",
    script_sha256: scriptSha,
    color_profile: "srgb",
    viewport: { width: VIEWPORT_W, height: VIEWPORT_H, device_pixel_ratio: 1 },
    region_ids: REGION_IDS,
    modes: modesOut,
  };

  fs.mkdirSync(path.dirname(OUT_JSON), { recursive: true });
  fs.writeFileSync(OUT_JSON, JSON.stringify(doc, null, 2) + "\n", "utf8");
  console.log(`[capture] wrote ${OUT_JSON} (${Object.keys(modesOut).length} modes x ${REGION_IDS.length} regions = ${Object.keys(modesOut).length * REGION_IDS.length} crops)`);
}

main().catch((err) => {
  console.error("[capture] FATAL:", err);
  process.exit(1);
});
