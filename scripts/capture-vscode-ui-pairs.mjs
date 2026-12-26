#!/usr/bin/env node
/**
 * Cross-engine interactive UI-pair golden recorder for VS Code 1.151.1 (MIT).
 *
 * Replays all 7 declarative step schemas under specs/ui-pairs/*.steps.json (42 frames total)
 * across 3 theme/layout modes:
 *   - dark_2026_modern     ("Dark 2026",   modernUI: true)
 *   - light_2026_modern    ("Light 2026",  modernUI: true)
 *   - dark_modern_classic  ("Dark Modern", modernUI: false)
 *
 * Produces:
 *   - 3 x 42 = 126 tight sRGB golden PNGs under specs/ui-pairs/golden/<mode>/<frame_id>.png
 *   - specs/vscode-1.151.1-ui-pairs.json with resolved steps, DOM probes, swatches, and glyph_boxes
 *
 * Zero focus stealing: never invokes `open`, `osascript ... activate`, or `BrowserWindow.focus()`.
 * Pure sRGB (--force-color-profile=srgb, --force-device-scale-factor=1).
 * Exits non-zero on any capture or validation failure.
 */

import { execFileSync } from "node:child_process";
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

const STEPS_DIR = path.join(REPO_ROOT, "specs", "ui-pairs");
const OUT_GOLDEN_ROOT = path.join(STEPS_DIR, "golden");
const OUT_JSON = path.join(REPO_ROOT, "specs", "vscode-1.151.1-ui-pairs.json");

const MODES = [
  { id: "dark_2026_modern", colorTheme: "Dark 2026", modernUI: true },
  { id: "light_2026_modern", colorTheme: "Light 2026", modernUI: true },
  { id: "dark_modern_classic", colorTheme: "Dark Modern", modernUI: false },
];

const DEFAULT_VSCODE_CLI =
  process.env.VSCODE_CLI_BIN ||
  path.join(path.dirname(DEFAULT_VSCODE_BIN), "..", "Resources", "app", "bin", "code");
const VSIX_FIXTURES_DIR = path.join(REPO_ROOT, "specs", "ui-pairs", "fixtures", "vsix");

const SUITE_FILES = [
  "01_shell_hover_active_tooltips.steps.json",
  "02_modern_connected_tabs_breadcrumbs.steps.json",
  "03_ten_zone_context_menus_and_submenus.steps.json",
  "04_quick_input_highlights_gear_keycaps.steps.json",
  "05_explorer_focus_blur_toolbar_scroll.steps.json",
  "06_find_search_settings_forms.steps.json",
  "07_panel_terminal_sash_notifications.steps.json",
  "08_blindspot_panels_and_extensions.steps.json",
];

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
    found.sort(
      (a, b) =>
        b.parts[0] - a.parts[0] ||
        b.parts[1] - a.parts[1] ||
        b.parts[2] - a.parts[2]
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
    throw new Error(
      `Invalid clamped crop rect: ${JSON.stringify({ rect, pad, x0, y0, width, height })}`
    );
  }
  return { x: x0, y: y0, width, height };
}

function parsePngDimensions(buf) {
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  if (buf.length < 24 || !buf.subarray(0, 8).equals(sig)) {
    throw new Error("Captured buffer is not a valid PNG");
  }
  return {
    width: buf.readUInt32BE(16),
    height: buf.readUInt32BE(20),
  };
}

function buildFixtureRecipe() {
  const files = {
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
    "src/utils/math.rs": [
      "pub fn clamp_i32(v: i32, lo: i32, hi: i32) -> i32 {",
      "    v.max(lo).min(hi)",
      "}",
      "",
    ].join("\n"),
    "README.md": [
      "# ui-pair-ws",
      "",
      "Deterministic fixture workspace for cross-engine VS Code / WorkbenchApp UI-pair parity captures.",
      "",
    ].join("\n"),
    ".vscode/settings.json":
      JSON.stringify({ "editor.fontSize": 13, "editor.tabSize": 4 }, null, 2) + "\n",
    ".vscode/tasks.json":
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
      ) + "\n",
  };
  const modulesCount = 28;
  for (let i = 1; i <= modulesCount; i++) {
    const id = String(i).padStart(2, "0");
    files[`src/modules/mod_${id}.rs`] = `pub const MOD_${id}: u32 = ${i};\n`;
  }
  const modifiedAfterCommit = {
    "src/lib.rs": [
      "pub fn add(a: i32, b: i32) -> i32 {",
      "    // modified tracked file for SCM UI-pair frame 03_08",
      "    a + b",
      "}",
      "",
    ].join("\n"),
  };
  return {
    name: "ui-pair-ws",
    files,
    git_initialized: true,
    git_modified_files: Object.keys(modifiedAfterCommit),
    modified_contents: modifiedAfterCommit,
    generated_modules_count: modulesCount,
  };
}

function createFixtureWorkspace(wsDir, recipe) {
  fs.mkdirSync(wsDir, { recursive: true });
  for (const [rel, content] of Object.entries(recipe.files)) {
    const abs = path.join(wsDir, rel);
    fs.mkdirSync(path.dirname(abs), { recursive: true });
    fs.writeFileSync(abs, content, "utf8");
  }
  execFileSync("git", ["init", "-q", "-b", "main"], { cwd: wsDir });
  execFileSync("git", ["config", "user.name", "UI Pair Fixture"], { cwd: wsDir });
  execFileSync("git", ["config", "user.email", "uipair@example.com"], { cwd: wsDir });
  execFileSync("git", ["add", "."], { cwd: wsDir });
  execFileSync("git", ["commit", "-q", "-m", "initial fixture"], { cwd: wsDir });
  for (const [rel, content] of Object.entries(recipe.modified_contents)) {
    fs.writeFileSync(path.join(wsDir, rel), content, "utf8");
  }
}

function loadSuites() {
  const suites = [];
  let totalFrames = 0;
  for (const file of SUITE_FILES) {
    const full = path.join(STEPS_DIR, file);
    const data = JSON.parse(fs.readFileSync(full, "utf8"));
    suites.push({ file, ...data });
    totalFrames += data.frames.length;
  }
  if (totalFrames !== 48) {
    throw new Error(`Expected exactly 48 frames across 8 suites, found ${totalFrames}`);
  }
  return suites;
}

async function installRendererHelpers(win) {
  await win.evaluate(() => {
    function parseRgba(str) {
      if (!str || str === "transparent") return [0, 0, 0, 0];
      const m = str.match(
        /rgba?\(([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:[,\s/]+([\d.]+))?\)/
      );
      if (m) {
        return [
          Number(m[1]),
          Number(m[2]),
          Number(m[3]),
          m[4] === undefined ? 1 : Number(m[4]),
        ];
      }
      const s = str.match(
        /color\(srgb\s+([\d.]+)\s+([\d.]+)\s+([\d.]+)(?:\s*\/\s*([\d.]+))?\)/
      );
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

    function workbenchFallback() {
      const isDark = document
        .querySelector(".monaco-workbench")
        ?.classList.contains("vs-dark");
      return isDark ? [18, 19, 20, 1] : [255, 255, 255, 1];
    }

    function compositedBg(el) {
      const chain = [];
      let cur = el;
      while (cur && cur.nodeType === 1) {
        const bg = parseRgba(getComputedStyle(cur).backgroundColor);
        if (bg && bg[3] > 0) chain.push(bg);
        cur = cur.parentElement;
      }
      let acc = workbenchFallback();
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

    function isVisibleRect(r) {
      return r && r.width > 0.5 && r.height > 0.5;
    }

    function isElementVisible(el) {
      if (!el || el.nodeType !== 1) return false;
      const cs = getComputedStyle(el);
      if (cs.display === "none" || cs.visibility === "hidden") return false;
      if (parseFloat(cs.opacity || "1") <= 0.02) return false;
      const r = el.getBoundingClientRect();
      return isVisibleRect(r);
    }

    function collectRoots(root = document, acc = []) {
      acc.push(root);
      const els = root.querySelectorAll ? root.querySelectorAll("*") : [];
      for (const el of els) {
        if (el.shadowRoot) collectRoots(el.shadowRoot, acc);
      }
      return acc;
    }

    function deepQueryAll(selector) {
      const out = [];
      for (const root of collectRoots(document)) {
        for (const el of root.querySelectorAll(selector)) {
          out.push(el);
        }
      }
      return out;
    }

    function deepElementFromPoint(x, y) {
      let el = document.elementFromPoint(x, y);
      while (el && el.shadowRoot) {
        const inner = el.shadowRoot.elementFromPoint(x, y);
        if (!inner || inner === el) break;
        el = inner;
      }
      return el;
    }

    function queryAllVisible(selector, textMatch) {
      let list = deepQueryAll(selector).filter(isElementVisible);
      if (textMatch) {
        const needle = textMatch.toLowerCase();
        list = list.filter((el) =>
          (el.textContent || "").toLowerCase().includes(needle)
        );
      }
      return list;
    }

    function resolveEl(selector, nth = 0, textMatch = null) {
      const list = queryAllVisible(selector, textMatch);
      if (list.length === 0) return null;
      if (nth >= 0 && nth < list.length) return list[nth];
      return null;
    }

    function snapElement(el) {
      if (!el) return null;
      const b = el.getBoundingClientRect();
      if (!isVisibleRect(b)) return null;
      const cs = getComputedStyle(el);
      const compBg = compositedBg(el);
      const compFg = compositedColor(cs.color, compBg);
      const compBorder = compositedColor(cs.borderColor, compBg);
      const compOutline = compositedColor(cs.outlineColor, compBg);
      return {
        tag: el.tagName.toLowerCase(),
        class_name: typeof el.className === "string" ? el.className : "",
        text: (el.textContent || "").trim().slice(0, 120),
        aria_label: el.getAttribute("aria-label") || null,
        rect: {
          x: Math.round(b.x * 100) / 100,
          y: Math.round(b.y * 100) / 100,
          width: Math.round(b.width * 100) / 100,
          height: Math.round(b.height * 100) / 100,
        },
        styles: {
          backgroundColor: cs.backgroundColor,
          color: cs.color,
          borderColor: cs.borderColor,
          borderTopWidth: cs.borderTopWidth,
          borderBottomWidth: cs.borderBottomWidth,
          borderLeftWidth: cs.borderLeftWidth,
          borderRightWidth: cs.borderRightWidth,
          borderRadius: cs.borderRadius,
          outline: cs.outline,
          outlineWidth: cs.outlineWidth,
          fontSize: cs.fontSize,
          fontWeight: cs.fontWeight,
          opacity: cs.opacity,
          boxShadow: cs.boxShadow,
        },
        swatches: {
          background_hex: compBg,
          foreground_hex: compFg,
          border_hex: compBorder,
          outline_hex: compOutline,
        },
      };
    }

    function intersectClip(rect, clip) {
      const x0 = Math.max(rect.x, clip.x);
      const y0 = Math.max(rect.y, clip.y);
      const x1 = Math.min(rect.x + rect.width, clip.x + clip.width);
      const y1 = Math.min(rect.y + rect.height, clip.y + clip.height);
      if (x1 - x0 < 1 || y1 - y0 < 1) return null;
      return {
        x: Math.round(x0 * 100) / 100,
        y: Math.round(y0 * 100) / 100,
        width: Math.round((x1 - x0) * 100) / 100,
        height: Math.round((y1 - y0) * 100) / 100,
      };
    }

    function extractGlyphBoxes(clip) {
      const out = [];
      const seen = new Set();

      const addBox = (kind, text, rawRect, el, fontWeightOverride = null) => {
        const inter = intersectClip(rawRect, clip);
        if (!inter) return;
        const cx = inter.x + inter.width / 2;
        const cy = inter.y + inter.height / 2;
        // Skip boxes completely occluded by an overlay (menu/tooltip/dropdown/quick-input)
        const topEl = deepElementFromPoint(cx, cy);
        if (topEl && el && !el.contains(topEl) && !topEl.contains(el)) {
          // Allow pseudo-element/icon wrappers inside same parent row
          const sameOverlay =
            topEl.closest(".monaco-menu, .monaco-hover, .quick-input-widget, .monaco-breadcrumbs-picker, .monaco-select-box-dropdown-container") ===
            el.closest(".monaco-menu, .monaco-hover, .quick-input-widget, .monaco-breadcrumbs-picker, .monaco-select-box-dropdown-container");
          if (!sameOverlay) return;
        }
        const key = `${kind}|${Math.round(inter.x)}|${Math.round(inter.y)}|${Math.round(inter.width)}|${Math.round(inter.height)}|${(text || "").slice(0, 16)}`;
        if (seen.has(key)) return;
        seen.add(key);

        const cs = getComputedStyle(el);
        const bg = compositedBg(el);
        const fg = compositedColor(cs.color, bg) || "#FFFFFF";
        out.push({
          kind,
          text: (text || "").slice(0, 64),
          rect: inter,
          local_rect: {
            x: Math.round((inter.x - clip.x) * 100) / 100,
            y: Math.round((inter.y - clip.y) * 100) / 100,
            width: inter.width,
            height: inter.height,
          },
          fg_hex: fg,
          font_weight: fontWeightOverride || cs.fontWeight || "400",
        });
      };

      const checkOpacityChain = (el) => {
        let cur = el;
        while (cur && cur.nodeType === 1) {
          const cs = getComputedStyle(cur);
          if (cs.display === "none" || cs.visibility === "hidden") return false;
          if (parseFloat(cs.opacity || "1") <= 0.05) return false;
          cur = cur.parentElement;
        }
        return true;
      };

      // 1. Keycaps
      for (const el of deepQueryAll(".monaco-keybinding-key")) {
        if (!checkOpacityChain(el)) continue;
        const r = el.getBoundingClientRect();
        if (!isVisibleRect(r) || !intersectClip(r, clip)) continue;
        addBox("keycap", (el.textContent || "").trim(), r, el);
      }

      // 2. Match highlights
      for (const el of deepQueryAll(".highlight")) {
        if (!checkOpacityChain(el)) continue;
        const r = el.getBoundingClientRect();
        if (!isVisibleRect(r) || !intersectClip(r, clip)) continue;
        const txt = (el.textContent || "").trim();
        if (!txt) continue;
        addBox("highlight", txt, r, el);
      }

      // 3. Codicon / Seti icons
      for (const el of deepQueryAll(".codicon")) {
        if (!checkOpacityChain(el)) continue;
        const r = el.getBoundingClientRect();
        if (!isVisibleRect(r) || !intersectClip(r, clip)) continue;
        if (r.width > 48 || r.height > 48) continue;
        const before = getComputedStyle(el, "::before");
        if (!before || !before.content || before.content === "none" || before.content === '""') {
          continue;
        }
        const iconCls = [...el.classList].find((c) => c.startsWith("codicon-")) || "codicon";
        addBox("icon", iconCls, r, el);
      }

      // 4. Visible text nodes inside crop_box (including shadow roots; skipping keycaps/highlights already recorded)
      const maxBoxes = 240;
      for (const root of collectRoots(document)) {
        if (out.length >= maxBoxes) break;
        const walkRoot = root === document ? document.body : root;
        if (!walkRoot) continue;
        const walker = document.createTreeWalker(walkRoot, NodeFilter.SHOW_TEXT);
        let node;
        while ((node = walker.nextNode()) && out.length < maxBoxes) {
          const text = node.nodeValue ? node.nodeValue.trim() : "";
          if (!text) continue;
          const parent = node.parentElement;
          if (!parent || !checkOpacityChain(parent)) continue;
          if (parent.closest(".monaco-keybinding-key, .highlight")) continue;
          const range = document.createRange();
          range.selectNodeContents(node);
          const rects = [...range.getClientRects()];
          for (const r of rects) {
            if (!isVisibleRect(r) || !intersectClip(r, clip)) continue;
            addBox("text", text, r, parent);
            if (out.length >= maxBoxes) break;
          }
        }
      }

      return out;
    }

    window.__rscodeUiPairs = {
      queryAllVisible,
      resolveEl,
      snapElement,
      extractGlyphBoxes,
      isElementVisible,
    };
  });
}

async function waitForSelectorVisible(win, selector, textMatch = null, timeoutMs = 4500) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    const found = await win.evaluate(
      ({ sel, tm }) => !!window.__rscodeUiPairs.resolveEl(sel, 0, tm),
      { sel: selector, tm: textMatch }
    );
    if (found) return true;
    await win.waitForTimeout(80);
  }
  return false;
}

async function resolveTargetPoint(win, target) {
  if (target.kind === "point") {
    return { x: round2(target.x), y: round2(target.y), rect: null };
  }
  if (target.kind !== "selector") {
    throw new Error(`Unknown target kind: ${target.kind}`);
  }
  const ok = await waitForSelectorVisible(
    win,
    target.selector,
    target.text_match || null,
    target.optional ? 1000 : 5000
  );
  if (!ok) {
    if (target.optional) return null;
    throw new Error(`Target selector not visible: ${JSON.stringify(target)}`);
  }
  const res = await win.evaluate(
    ({ sel, nth, tm, anchor, ox, oy }) => {
      const el = window.__rscodeUiPairs.resolveEl(sel, nth || 0, tm || null);
      if (!el) return null;
      const r = el.getBoundingClientRect();
      let x = r.x + r.width / 2;
      let y = r.y + r.height / 2;
      if (anchor === "left_center") {
        x = r.x;
        y = r.y + r.height / 2;
      } else if (anchor === "top_left") {
        x = r.x;
        y = r.y;
      } else if (anchor === "bottom_center") {
        x = r.x + r.width / 2;
        y = r.y + r.height;
      }
      x += ox || 0;
      y += oy || 0;
      return {
        x: Math.round(x * 100) / 100,
        y: Math.round(y * 100) / 100,
        rect: {
          x: Math.round(r.x * 100) / 100,
          y: Math.round(r.y * 100) / 100,
          width: Math.round(r.width * 100) / 100,
          height: Math.round(r.height * 100) / 100,
        },
      };
    },
    {
      sel: target.selector,
      nth: target.nth || 0,
      tm: target.text_match || null,
      anchor: target.anchor || "center",
      ox: target.offset_x || 0,
      oy: target.offset_y || 0,
    }
  );
  if (!res) {
    if (target.optional) return null;
    throw new Error(`Target resolved to null: ${JSON.stringify(target)}`);
  }
  return res;
}

async function resolveCropBox(win, spec) {
  const pad = spec.pad || 0;
  if (spec.kind === "selector") {
    const ok = await waitForSelectorVisible(win, spec.selector, spec.text_match || null, 5000);
    if (!ok) throw new Error(`Crop selector missing: ${JSON.stringify(spec)}`);
    const rect = await win.evaluate(
      ({ sel, nth, tm }) => {
        const el = window.__rscodeUiPairs.resolveEl(sel, nth || 0, tm || null);
        if (!el) return null;
        const r = el.getBoundingClientRect();
        return { x: r.x, y: r.y, width: r.width, height: r.height };
      },
      { sel: spec.selector, nth: spec.nth || 0, tm: spec.text_match || null }
    );
    return clampClip(rect, pad);
  }
  if (spec.kind === "selector_capped") {
    const ok = await waitForSelectorVisible(win, spec.selector, spec.text_match || null, 5000);
    if (!ok) throw new Error(`Crop selector_capped missing: ${JSON.stringify(spec)}`);
    const rect = await win.evaluate(
      ({ sel, nth, tm, maxH }) => {
        const el = window.__rscodeUiPairs.resolveEl(sel, nth || 0, tm || null);
        if (!el) return null;
        const r = el.getBoundingClientRect();
        return {
          x: r.x,
          y: r.y,
          width: r.width,
          height: maxH ? Math.min(r.height, maxH) : r.height,
        };
      },
      {
        sel: spec.selector,
        nth: spec.nth || 0,
        tm: spec.text_match || null,
        maxH: spec.max_height || null,
      }
    );
    return clampClip(rect, pad);
  }
  if (spec.kind === "selector_band") {
    const ok = await waitForSelectorVisible(win, spec.selector, null, 5000);
    if (!ok) throw new Error(`Crop selector_band missing: ${JSON.stringify(spec)}`);
    const rect = await win.evaluate(
      ({ sel, nth, w, h }) => {
        const el = window.__rscodeUiPairs.resolveEl(sel, nth || 0, null);
        if (!el) return null;
        const r = el.getBoundingClientRect();
        const cx = r.x + r.width / 2;
        const cy = r.y + Math.min(r.height / 2, 220);
        return { x: cx - w / 2, y: Math.max(0, cy - h / 2), width: w, height: h };
      },
      { sel: spec.selector, nth: spec.nth || 0, w: spec.width || 120, h: spec.height || 260 }
    );
    return clampClip(rect, pad);
  }
  if (spec.kind === "union") {
    const rects = [];
    for (const t of spec.targets) {
      const ok = await waitForSelectorVisible(
        win,
        t.selector,
        t.text_match || null,
        t.required === false ? 800 : 5000
      );
      if (!ok) {
        if (t.required === false) continue;
        throw new Error(`Union crop target missing: ${JSON.stringify(t)}`);
      }
      const r = await win.evaluate(
        ({ sel, nth, tm }) => {
          const el = window.__rscodeUiPairs.resolveEl(sel, nth || 0, tm || null);
          if (!el) return null;
          const b = el.getBoundingClientRect();
          return { x: b.x, y: b.y, width: b.width, height: b.height };
        },
        { sel: t.selector, nth: t.nth || 0, tm: t.text_match || null }
      );
      if (r) rects.push(r);
    }
    if (rects.length === 0) throw new Error(`Union crop produced zero rects: ${JSON.stringify(spec)}`);
    const x0 = Math.min(...rects.map((r) => r.x));
    const y0 = Math.min(...rects.map((r) => r.y));
    const x1 = Math.max(...rects.map((r) => r.x + r.width));
    const y1 = Math.max(...rects.map((r) => r.y + r.height));
    return clampClip({ x: x0, y: y0, width: x1 - x0, height: y1 - y0 }, pad);
  }
  if (spec.kind === "selector_all_union") {
    const ok = await waitForSelectorVisible(win, spec.selector, null, 5000);
    if (!ok) throw new Error(`selector_all_union missing: ${JSON.stringify(spec)}`);
    const rect = await win.evaluate((sel) => {
      const els = window.__rscodeUiPairs.queryAllVisible(sel, null);
      if (!els.length) return null;
      const rs = els.map((e) => e.getBoundingClientRect());
      const x0 = Math.min(...rs.map((r) => r.x));
      const y0 = Math.min(...rs.map((r) => r.y));
      const x1 = Math.max(...rs.map((r) => r.x + r.width));
      const y1 = Math.max(...rs.map((r) => r.y + r.height));
      return { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
    }, spec.selector);
    return clampClip(rect, pad);
  }
  throw new Error(`Unknown crop_box kind: ${spec.kind}`);
}

async function ensureActivityView(win, label) {
  const checked = await win.evaluate((lbl) => {
    const items = [...document.querySelectorAll(".part.activitybar .action-item")];
    const match = items.find((item) => {
      const a = item.querySelector("a[aria-label]");
      return a && (a.getAttribute("aria-label") || "").includes(lbl);
    });
    return match ? match.classList.contains("checked") : false;
  }, label);
  if (!checked) {
    const pt = await win.evaluate((lbl) => {
      const items = [...document.querySelectorAll(".part.activitybar .action-item")];
      const match = items.find((item) => {
        const a = item.querySelector("a[aria-label]");
        return a && (a.getAttribute("aria-label") || "").includes(lbl);
      });
      if (!match) return null;
      const r = match.getBoundingClientRect();
      return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
    }, label);
    if (!pt) throw new Error(`Activity Bar view not found: ${label}`);
    await win.mouse.click(pt.x, pt.y);
    await win.waitForTimeout(450);
  }
}

async function openFileViaQuickOpen(win, filename) {
  await win.keyboard.press("Escape");
  await win.waitForTimeout(120);
  const cc = await resolveTargetPoint(win, {
    kind: "selector",
    selector: ".command-center-quick-pick",
    anchor: "center",
  });
  await win.mouse.click(cc.x, cc.y);
  await win.waitForSelector(".quick-input-widget", { timeout: 8000 });
  await win.keyboard.type(path.basename(filename));
  await win.waitForTimeout(400);
  await win.keyboard.press("Enter");
  await win.waitForTimeout(700);
}

async function runCommand(win, command) {
  if (command === "Problems: Focus on Problems View") {
    await win.keyboard.press("Escape");
    await win.waitForTimeout(100);
    await win.keyboard.press("Meta+Shift+M");
    await win.waitForTimeout(450);
    return;
  }
  if (command === "Search: Ensure Replace Expanded") {
    const info = await win.evaluate(() => {
      const b = document.querySelector(".search-widget .toggle-replace-button");
      if (!b) return null;
      const r = b.getBoundingClientRect();
      return {
        expanded: b.getAttribute("aria-expanded") === "true",
        x: r.x + r.width / 2,
        y: r.y + r.height / 2,
      };
    });
    if (info && !info.expanded) {
      await win.mouse.click(info.x, info.y);
      await win.waitForTimeout(250);
    }
    return;
  }
  await win.keyboard.press("Escape");
  await win.waitForTimeout(120);
  const cc = await resolveTargetPoint(win, {
    kind: "selector",
    selector: ".command-center-quick-pick",
    anchor: "center",
  });
  await win.mouse.click(cc.x, cc.y);
  await win.waitForSelector(".quick-input-widget", { timeout: 8000 });
  await win.keyboard.type(`>${command}`);
  await win.waitForTimeout(400);
  await win.keyboard.press("Enter");
  await win.waitForTimeout(650);
}

async function expandExplorerFolder(win, name) {
  await ensureActivityView(win, "Explorer");
  const expanded = await win.evaluate((folderName) => {
    const row = [...document.querySelectorAll(".explorer-folders-view .monaco-list-row")].find(
      (r) => (r.textContent || "").trim() === folderName || (r.getAttribute("aria-label") || "").startsWith(folderName)
    );
    if (!row) return "missing";
    return row.getAttribute("aria-expanded") === "true" ? "open" : "closed";
  }, name);
  if (expanded === "closed") {
    const pt = await win.evaluate((folderName) => {
      const row = [...document.querySelectorAll(".explorer-folders-view .monaco-list-row")].find(
        (r) => (r.textContent || "").trim() === folderName || (r.getAttribute("aria-label") || "").startsWith(folderName)
      );
      if (!row) return null;
      const r = row.getBoundingClientRect();
      return { x: r.x + 40, y: r.y + r.height / 2 };
    }, name);
    if (pt) {
      await win.mouse.click(pt.x, pt.y);
      await win.waitForTimeout(300);
    }
  }
}

async function executeStepList(win, steps, ctx) {
  const resolved = [];
  let captured = null;

  for (const step of steps || []) {
    const action = step.action;
    if (action === "move_to") {
      const pt = await resolveTargetPoint(win, step.target);
      if (!pt) continue;
      await win.mouse.move(pt.x, pt.y, step.steps ? { steps: step.steps } : undefined);
      resolved.push({ action, x: pt.x, y: pt.y, semantic: step.target.semantic || null });
    } else if (action === "hover_dwell_ms") {
      await win.waitForTimeout(step.ms);
      resolved.push({ action, ms: step.ms });
    } else if (action === "mouse_down") {
      const pt = await resolveTargetPoint(win, step.target);
      if (!pt) continue;
      await win.mouse.move(pt.x, pt.y);
      await win.mouse.down({ button: step.button || "left" });
      resolved.push({ action, x: pt.x, y: pt.y, semantic: step.target.semantic || null });
    } else if (action === "mouse_up") {
      const pt = await resolveTargetPoint(win, step.target);
      if (pt) await win.mouse.move(pt.x, pt.y);
      await win.mouse.up({ button: step.button || "left" });
      resolved.push({ action, x: pt?.x ?? null, y: pt?.y ?? null, semantic: step.target.semantic || null });
    } else if (action === "click") {
      const pt = await resolveTargetPoint(win, step.target);
      if (!pt) continue;
      await win.mouse.click(pt.x, pt.y, { button: step.button || "left" });
      resolved.push({ action, x: pt.x, y: pt.y, semantic: step.target.semantic || null });
    } else if (action === "double_click") {
      const pt = await resolveTargetPoint(win, step.target);
      if (!pt) continue;
      await win.mouse.dblclick(pt.x, pt.y);
      resolved.push({ action, x: pt.x, y: pt.y, semantic: step.target.semantic || null });
    } else if (action === "right_click") {
      const pt = await resolveTargetPoint(win, step.target);
      if (!pt) continue;
      await win.mouse.click(pt.x, pt.y, { button: "right" });
      resolved.push({ action, x: pt.x, y: pt.y, semantic: step.target.semantic || null });
    } else if (action === "type_text") {
      await win.keyboard.type(step.text);
      resolved.push({ action, text: step.text });
    } else if (action === "key_press") {
      await win.keyboard.press(step.key);
      resolved.push({ action, key: step.key });
    } else if (action === "scroll_wheel") {
      const pt = await resolveTargetPoint(win, step.target);
      if (!pt) continue;
      await win.mouse.move(pt.x, pt.y);
      await win.mouse.wheel(step.delta_x || 0, step.delta_y || 0);
      resolved.push({
        action,
        x: pt.x,
        y: pt.y,
        delta_x: step.delta_x || 0,
        delta_y: step.delta_y || 0,
        semantic: step.target.semantic || null,
      });
    } else if (action === "open_file") {
      await openFileViaQuickOpen(win, step.file);
      resolved.push({ action, file: step.file });
    } else if (action === "ensure_activity_view") {
      await ensureActivityView(win, step.label);
      resolved.push({ action, label: step.label });
    } else if (action === "run_command") {
      await runCommand(win, step.command);
      resolved.push({ action, command: step.command });
    } else if (action === "expand_explorer_folder") {
      await expandExplorerFolder(win, step.name);
      resolved.push({ action, name: step.name });
    } else if (action === "capture_frame") {
      const clip = await resolveCropBox(win, step.crop_box);
      const relPath = `specs/ui-pairs/golden/${ctx.modeId}/${step.frame_id}.png`;
      const absPath = path.join(REPO_ROOT, relPath);
      fs.mkdirSync(path.dirname(absPath), { recursive: true });
      const png = await win.screenshot({ clip, animations: "allow" });
      const dims = parsePngDimensions(png);
      if (dims.width !== clip.width || dims.height !== clip.height) {
        throw new Error(
          `${ctx.modeId}/${step.frame_id}: PNG dims ${dims.width}x${dims.height} != clip ${clip.width}x${clip.height}`
        );
      }
      fs.writeFileSync(absPath, png);

      const domProbes = await win.evaluate((probes) => {
        const out = {};
        for (const p of probes || []) {
          const el = window.__rscodeUiPairs.resolveEl(
            p.selector,
            p.nth || 0,
            p.text_match || null
          );
          out[p.name] = el ? window.__rscodeUiPairs.snapElement(el) : null;
        }
        return out;
      }, step.dom_probes || []);

      const glyphBoxes = await win.evaluate(
        (c) => window.__rscodeUiPairs.extractGlyphBoxes(c),
        clip
      );

      captured = {
        frame_id: step.frame_id,
        suite: step.suite,
        path: relPath,
        sha256: sha256Buffer(png),
        bytes: png.length,
        width: dims.width,
        height: dims.height,
        crop_box: clip,
        dom_probes: domProbes,
        glyph_boxes: glyphBoxes,
      };
      // Assert real CSS `:hover` state matched on hover-critical frames so unfocused captures can't silently pass.
      if (step.frame_id === "02_02_inactive_tab_hover_close_x" || step.frame_id === "08_05_classic_and_modern_tab_close_visibility") {
        const hovered = await win.evaluate(() => !!document.querySelector(".tabs-container > .tab:not(.active):hover"));
        if (!hovered) {
          throw new Error(`${ctx.modeId}/${step.frame_id}: expected .tab:not(.active):hover to match before capture!`);
        }
      } else if (step.frame_id === "05_01_explorer_header_hover_4_actions") {
        const hovered = await win.evaluate(() => !!document.querySelector(".part.sidebar .pane-header:hover"));
        if (!hovered) {
          throw new Error(`${ctx.modeId}/${step.frame_id}: expected .part.sidebar .pane-header:hover to match before capture!`);
        }
      } else if (step.frame_id === "07_01_panel_tab_hover_and_switch" || step.frame_id === "08_06_bottom_panel_problems_and_output_toolbar") {
        const hovered = await win.evaluate(() => !!document.querySelector(".part.panel .composite-bar .action-item:hover"));
        if (!hovered) {
          throw new Error(`${ctx.modeId}/${step.frame_id}: expected panel tab :hover to match before capture!`);
        }
      }
      resolved.push({ action, frame_id: step.frame_id, crop_box: clip });
    } else {
      throw new Error(`Unknown step action: ${action}`);
    }
  }

  return { resolved, captured };
}

async function resetSidebarWidthToFactory(win, targetWidth = 300) {
  for (let attempt = 0; attempt < 3; attempt++) {
    const cur = await win.evaluate(() => {
      const sb = document.querySelector(".part.sidebar");
      const sash = document.querySelector(".monaco-sash.vertical:not(.disabled)");
      if (!sb || !sash) return null;
      const sr = sb.getBoundingClientRect();
      const sh = sash.getBoundingClientRect();
      return {
        sbWidth: sr.width,
        sashX: sh.x + sh.width / 2,
        sashY: sh.y + Math.min(sh.height / 2, 220),
      };
    });
    if (!cur) return;
    const dx = targetWidth - cur.sbWidth;
    if (Math.abs(dx) <= 1.0) {
      console.log(`  [sash-reset] sidebar width=${cur.sbWidth.toFixed(1)}px (OK)`);
      return;
    }
    await win.mouse.move(cur.sashX, cur.sashY);
    await win.mouse.down();
    await win.mouse.move(cur.sashX + dx, cur.sashY, { steps: 6 });
    await win.mouse.up();
    await win.waitForTimeout(200);
  }
  const finalW = await win.evaluate(() => {
    const sb = document.querySelector(".part.sidebar");
    return sb ? sb.getBoundingClientRect().width : -1;
  });
  if (Math.abs(finalW - targetWidth) > 2.0) {
    throw new Error(`Failed to reset sidebar width to ${targetWidth}px (got ${finalW}px)`);
  }
}

async function captureMode(playwright, mode, suites, recipe) {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "rc-uip-"));
  const userData = path.join(tmp, "u");
  const extDir = path.join(tmp, "e");
  const wsDir = path.join(tmp, recipe.name);
  fs.mkdirSync(path.join(userData, "User"), { recursive: true });
  fs.mkdirSync(extDir, { recursive: true });
  createFixtureWorkspace(wsDir, recipe);
  preinstallVsixFixtures(userData, extDir);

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
        "workbench.hover.delay": 150,
        "editor.hover.delay": 150,
        "editor.minimap.enabled": true,
        "files.autoSave": "afterDelay",
        "explorer.compactFolders": false,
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

    const win = await app.firstWindow({ timeout: 30000 });
    await win.waitForSelector(".part.titlebar", { timeout: 30000 });
    // Non-intrusive Chromium focus emulation so macOS background Electron keeps CSS `:hover` active
    // on synthetic Playwright `mouse.move` without calling `open`, `osascript`, or `BrowserWindow.focus()`.
    const cdp = await win.context().newCDPSession(win);
    await cdp.send("Emulation.setFocusEmulationEnabled", { enabled: true });

    const versions = await app.evaluate(({ app: electronApp }) => ({
      vscode_version: electronApp.getVersion(),
      electron_version: process.versions.electron,
      chrome_version: process.versions.chrome,
      node_version: process.versions.node,
    }));

    // Integer bounds only; zero BrowserWindow.focus() / osascript / open hacks.
    await app.evaluate(
      ({ BrowserWindow }, dims) => {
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
        }
      },
      { w: VIEWPORT_W, h: VIEWPORT_H }
    );
    await win.waitForSelector(".part.titlebar:not(.inactive)", { timeout: 8000 }).catch(() => {});
    await win.waitForTimeout(2200);
    await installRendererHelpers(win);

    const envMeta = await win.evaluate(() => ({
      inner_width: window.innerWidth,
      inner_height: window.innerHeight,
      device_pixel_ratio: window.devicePixelRatio,
      titlebar_active: !document.querySelector(".part.titlebar")?.classList.contains("inactive"),
      workbench_classes: document.querySelector(".monaco-workbench")?.className || "",
    }));
    if (envMeta.device_pixel_ratio !== 1) {
      throw new Error(`Expected devicePixelRatio === 1, got ${envMeta.device_pixel_ratio}`);
    }
    if (envMeta.inner_width !== VIEWPORT_W || envMeta.inner_height !== VIEWPORT_H) {
      throw new Error(
        `Expected viewport ${VIEWPORT_W}x${VIEWPORT_H}, got ${envMeta.inner_width}x${envMeta.inner_height}`
      );
    }

    const framesOut = {};
    const ctx = { modeId: mode.id };

    // Capture startup toast frame (07_04) FIRST while tasks.json runOn:folderOpen toast is live.
    const toastSuite = suites.find((s) => s.suite === "07_panel_terminal_sash_notifications");
    const toastFrame = toastSuite.frames.find((f) => f.capture_phase === "startup_toast");
    if (toastFrame) {
      await win.waitForSelector(".notifications-toasts .notification-toast", { timeout: 10000 });
      await win.waitForTimeout(300);
      console.log(`  [${mode.id}] ${toastFrame.frame_id} (startup toast)`);
      const { resolved, captured } = await executeStepList(win, toastFrame.steps, ctx);
      await executeStepList(win, toastFrame.teardown, ctx);
      framesOut[toastFrame.frame_id] = {
        ...captured,
        resolved_steps: resolved,
      };
    }

    // Run all 8 suites in canonical order, skipping startup_toast already captured.
    for (const suite of suites) {
      if (suite.suite === "08_blindspot_panels_and_extensions") {
        // Undo 07_03 sash drag (+40px) before capturing Suite 08 so every crop uses factory width.
        await resetSidebarWidthToFactory(win, 300);
      }
      if (suite.setup && suite.setup.length) {
        await executeStepList(win, suite.setup, ctx);
      }
      for (const frame of suite.frames) {
        if (frame.capture_phase === "startup_toast") continue;
        console.log(`  [${mode.id}] ${frame.frame_id}`);
        const { resolved, captured } = await executeStepList(win, frame.steps, ctx);
        if (frame.teardown && frame.teardown.length) {
          await executeStepList(win, frame.teardown, ctx);
        }
        framesOut[frame.frame_id] = {
          ...captured,
          resolved_steps: resolved,
        };
      }
    }

    // Order frames canonically by suite & frame_id
    const orderedFrames = {};
    for (const suite of suites) {
      for (const frame of suite.frames) {
        if (!framesOut[frame.frame_id]) {
          throw new Error(`${mode.id}: missing captured frame ${frame.frame_id}`);
        }
        orderedFrames[frame.frame_id] = framesOut[frame.frame_id];
      }
    }

    return {
      versions,
      mode_data: {
        id: mode.id,
        color_theme: mode.colorTheme,
        modern_ui: mode.modernUI,
        color_profile: "srgb",
        device_scale_factor: 1,
        titlebar_active: envMeta.titlebar_active,
        viewport: { width: envMeta.inner_width, height: envMeta.inner_height },
        workbench_classes: envMeta.workbench_classes,
        frame_count: Object.keys(orderedFrames).length,
        frames: orderedFrames,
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

  const suites = loadSuites();
  const recipe = buildFixtureRecipe();
  const playwright = loadPlaywright();
  const scriptSha = sha256Buffer(fs.readFileSync(__filename));

  const selectedModes = modeFilter ? MODES.filter((m) => m.id === modeFilter) : MODES;
  if (selectedModes.length === 0) {
    throw new Error(`Unknown --mode ${modeFilter}`);
  }

  const modesOut = {};
  let versions = null;

  for (const mode of selectedModes) {
    console.log(
      `[ui-pair] capturing mode=${mode.id} (${mode.colorTheme}, modernUI=${mode.modernUI})`
    );
    const res = await captureMode(playwright, mode, suites, recipe);
    versions = res.versions;
    modesOut[mode.id] = res.mode_data;
    console.log(
      `[ui-pair] mode=${mode.id}: ${res.mode_data.frame_count}/48 frames captured OK`
    );
  }

  if (modeFilter) {
    console.log(
      `[ui-pair] single-mode run complete (${modeFilter}); skipping full manifest write`
    );
    return;
  }

  const totalPngs = Object.values(modesOut).reduce((acc, m) => acc + m.frame_count, 0);
  if (totalPngs !== 144) {
    throw new Error(`Expected 144 total golden PNGs, got ${totalPngs}`);
  }

  const doc = {
    schema_version: 1,
    capture_engine: "playwright-electron-ui-pair",
    vscode_version: versions.vscode_version,
    electron_version: versions.electron_version,
    chrome_version: versions.chrome_version,
    node_version: versions.node_version,
    color_profile: "srgb",
    device_scale_factor: 1,
    viewport: { width: VIEWPORT_W, height: VIEWPORT_H },
    script_path: "scripts/capture-vscode-ui-pairs.mjs",
    script_sha256: scriptSha,
    suites: suites.map((s) => ({
      suite: s.suite,
      file: `specs/ui-pairs/${s.file}`,
      frame_ids: s.frames.map((f) => f.frame_id),
    })),
    total_suites: suites.length,
    total_frames_per_mode: 48,
    total_pngs: totalPngs,
    fixture: recipe,
    modes: modesOut,
  };

  fs.mkdirSync(path.dirname(OUT_JSON), { recursive: true });
  fs.writeFileSync(OUT_JSON, JSON.stringify(doc, null, 2) + "\n", "utf8");
  console.log(
    `[ui-pair] wrote ${OUT_JSON} (${Object.keys(modesOut).length} modes x 48 frames = ${totalPngs} PNGs)`
  );
}

main().catch((err) => {
  console.error("[ui-pair] FATAL:", err);
  process.exit(1);
});
