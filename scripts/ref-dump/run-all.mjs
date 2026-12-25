#!/usr/bin/env node
/**
 * Orchestrates `scripts/ref-dump/` and writes `specs/vscode-1.151.1-ref/manifest.json`
 * with SHA-256 digests of every script in `scripts/ref-dump/` and all 4 dumped JSON files.
 *
 * Usage:
 *   node scripts/ref-dump/run-all.mjs
 */

import fs from "node:fs";
import path from "node:path";
import {
  OUT_DIR,
  REF_DUMP_DIR,
  readVscodeMetadata,
  sha256File,
  writeJson,
} from "./common.mjs";
import { dumpBundleMetadata } from "./dump-bundle-metadata.mjs";
import { dumpDomBoxes } from "./dump-dom-boxes.mjs";

const meta = readVscodeMetadata();
console.log(`[ref-dump] Dumping live DOM boxes, context menus & default keybindings via Playwright _electron.launch...`);
const domRes = await dumpDomBoxes();
console.log(`[ref-dump] Live DOM dump complete:`, JSON.stringify({
  sha256: domRes.sha256,
  total_states: domRes.total_states,
  total_live_menus: domRes.total_live_menus,
  side_bar_width: domRes.side_bar_width,
  live_keybinding_count: domRes.live_keybinding_count,
  versions: domRes.versions,
}));

console.log(`[ref-dump] Dumping bundle metadata from VS Code ${meta.vscode_version} (${meta.commit}) merged with live menus & keybindings...`);
const bundleRes = dumpBundleMetadata({
  liveMenus: domRes.live_menus,
  liveKeybindings: domRes.live_keybindings,
});
console.log(`[ref-dump] Bundle dump complete:`, JSON.stringify(bundleRes));

// Cross-check live sideBarWidth against bundle default
if (domRes.side_bar_width !== null && Math.round(domRes.side_bar_width) !== bundleRes.settings.layout_defaults.sideBarWidth) {
  console.warn(
    `[ref-dump] NOTE: live sidebar width=${domRes.side_bar_width} vs bundle default=${bundleRes.settings.layout_defaults.sideBarWidth}`
  );
}

// Compute SHA-256 digests for every script in scripts/ref-dump/
const scriptDigests = {};
for (const entry of fs.readdirSync(REF_DUMP_DIR).sort()) {
  const full = path.join(REF_DUMP_DIR, entry);
  if (fs.statSync(full).isFile()) {
    scriptDigests[`scripts/ref-dump/${entry}`] = sha256File(full);
  }
}

const fileNames = [
  "ref-dom-boxes.json",
  "ref-menus.json",
  "ref-commands-and-keys.json",
  "ref-core-settings.json",
];
const fileDigests = {};
for (const name of fileNames) {
  const full = path.join(OUT_DIR, name);
  fileDigests[`specs/vscode-1.151.1-ref/${name}`] = sha256File(full);
}

const manifest = {
  schema_version: 1,
  vscode_version: meta.vscode_version,
  vscode_commit: meta.commit,
  vscode_date: meta.date,
  electron_version: domRes.versions?.electron_version || "unknown",
  chrome_version: domRes.versions?.chrome_version || "unknown",
  node_version: domRes.versions?.node_version || "unknown",
  scripts: scriptDigests,
  files: fileDigests,
  summary: {
    ref_dom_boxes: {
      source: "live_dom",
      total_states: domRes.total_states,
      total_live_menus: domRes.total_live_menus,
      observed_sidebar_width: domRes.side_bar_width,
    },
    ref_menus: {
      source: "bundle_ast",
      sources: ["bundle_ast", "builtin_extension"],
      total_menu_ids: bundleRes.menus.total_menu_ids,
      total_entries: bundleRes.menus.total_entries,
    },
    ref_commands_and_keys: {
      source: "bundle_ast",
      sources: ["bundle_ast", "builtin_extension"],
      total_commands: bundleRes.commands.total_commands,
      total_keybinding_rules: bundleRes.commands.total_keybinding_rules,
    },
    ref_core_settings: {
      source: "bundle_ast",
      sources: ["bundle_ast", "builtin_extension"],
      total_settings: bundleRes.settings.total_settings,
      total_categories: bundleRes.settings.total_categories,
      layout_defaults: bundleRes.settings.layout_defaults,
    },
  },
};

const manifestSha = writeJson(path.join(OUT_DIR, "manifest.json"), manifest);
console.log(`[ref-dump] Wrote specs/vscode-1.151.1-ref/manifest.json (sha256=${manifestSha})`);
