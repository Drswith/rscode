#!/usr/bin/env node
/**
 * Shared helpers for `scripts/ref-dump/` — machine-dumping VS Code 1.151.1 authoritative truth.
 *
 * Reuses the `loadPlaywright()` resolution pattern from `scripts/capture-vscode-live-truth.mjs`.
 * Strictly forbids `open`, `osascript`, and `BrowserWindow.focus()`.
 */

import crypto from "node:crypto";
import fs from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

export const REPO_ROOT = path.resolve(__dirname, "..", "..");
export const REF_DUMP_DIR = __dirname;
export const OUT_DIR = path.join(REPO_ROOT, "specs", "vscode-1.151.1-ref");

export const DEFAULT_VSCODE_BIN =
  process.env.VSCODE_ELECTRON_BIN ||
  "/Applications/Visual Studio Code.app/Contents/MacOS/Code";

export const VSCODE_APP_RESOURCES =
  process.env.VSCODE_APP_RESOURCES ||
  "/Applications/Visual Studio Code.app/Contents/Resources/app";

export const VIEWPORT_W = 1280;
export const VIEWPORT_H = 800;

export function loadPlaywright() {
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

export function sha256Buffer(buf) {
  return crypto.createHash("sha256").update(buf).digest("hex");
}

export function sha256File(filePath) {
  return sha256Buffer(fs.readFileSync(filePath));
}

export function readVscodeMetadata() {
  const pkgPath = path.join(VSCODE_APP_RESOURCES, "package.json");
  const prodPath = path.join(VSCODE_APP_RESOURCES, "product.json");
  const pkg = JSON.parse(fs.readFileSync(pkgPath, "utf8"));
  const prod = JSON.parse(fs.readFileSync(prodPath, "utf8"));
  return {
    vscode_version: pkg.version || "unknown",
    commit: prod.commit || "unknown",
    date: prod.date || "unknown",
    name_short: prod.nameShort || "Code",
    app_resources: VSCODE_APP_RESOURCES,
  };
}

export function writeJson(filePath, data) {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  const body = JSON.stringify(data, null, 2) + "\n";
  fs.writeFileSync(filePath, body, "utf8");
  return sha256Buffer(Buffer.from(body, "utf8"));
}

export function createFixtureWorkspace(wsDir) {
  fs.mkdirSync(path.join(wsDir, "src", "modules"), { recursive: true });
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
  for (let i = 1; i <= 12; i++) {
    const idx = String(i).padStart(2, "0");
    fs.writeFileSync(
      path.join(wsDir, "src", "modules", `mod_${idx}.ts`),
      `export const mod${idx} = ${i};\n`
    );
  }
  fs.writeFileSync(
    path.join(wsDir, "README.md"),
    "# Ref Dump Fixture\n\nDeterministic workspace for VS Code 1.151.1 reference dump.\n"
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
 * Launches an isolated VS Code Electron instance at 1280x800, 1x scale, sRGB.
 * Never calls `open`, `osascript`, or `BrowserWindow.focus()`.
 */
export async function launchIsolatedVscode(playwright, { mode = "dark_2026_modern", colorTheme = "Dark 2026", modernUI = true, withTasksToast = false } = {}) {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "rscode-refdump-"));
  const userData = path.join(tmp, "user-data");
  const extDir = path.join(tmp, "extensions");
  const wsDir = path.join(tmp, "workspace");
  fs.mkdirSync(path.join(userData, "User"), { recursive: true });
  fs.mkdirSync(extDir, { recursive: true });
  createFixtureWorkspace(wsDir);
  if (!withTasksToast) {
    fs.rmSync(path.join(wsDir, ".vscode", "tasks.json"), { force: true });
  }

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
        "workbench.experimental.modernUI": modernUI,
        "workbench.colorTheme": colorTheme,
        "breadcrumbs.enabled": true,
        "terminal.integrated.tabs.enabled": true,
        "terminal.integrated.tabs.showActiveTerminal": "always",
        "editor.hover.delay": 50,
      },
      null,
      2
    )
  );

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
    env: { ...process.env },
    timeout: 30000,
  });

  const win = await app.firstWindow({ timeout: 30000 });
  await win.waitForSelector(".part.titlebar", { timeout: 30000 });

  const versions = await app.evaluate(({ app: electronApp }) => ({
    vscode_version: electronApp.getVersion(),
    electron_version: process.versions.electron,
    chrome_version: process.versions.chrome,
    node_version: process.versions.node,
  }));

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

  await win.waitForTimeout(2200);

  return {
    app,
    win,
    tmp,
    wsDir,
    mode,
    versions,
    async close() {
      try {
        await app.close();
      } catch {
        // ignore shutdown error
      }
      fs.rmSync(tmp, { recursive: true, force: true });
    },
  };
}
