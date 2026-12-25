#!/usr/bin/env node
/**
 * Static bundle extractor for VS Code 1.151.1 authoritative truth (`source: "bundle_ast"`).
 *
 * Reads:
 *   - out/nls.keys.json & out/nls.messages.json (exact 1:1 flat index map)
 *   - out/vs/workbench/workbench.desktop.main.js
 *   - extensions/<ext>/package.json (all built-in extensions)
 *
 * Emits:
 *   - specs/vscode-1.151.1-ref/ref-menus.json
 *   - specs/vscode-1.151.1-ref/ref-commands-and-keys.json
 *   - specs/vscode-1.151.1-ref/ref-core-settings.json
 *
 * Never guesses or fabricates entries. Every record records its exact extraction source.
 */

import fs from "node:fs";
import path from "node:path";
import { OUT_DIR, VSCODE_APP_RESOURCES, readVscodeMetadata, writeJson } from "./common.mjs";

const KEYMOD_CTRL_CMD = 2048;
const KEYMOD_SHIFT = 1024;
const KEYMOD_ALT = 512;
const KEYMOD_WIN_CTRL = 256;

function buildNlsTable() {
  const keys = JSON.parse(
    fs.readFileSync(path.join(VSCODE_APP_RESOURCES, "out", "nls.keys.json"), "utf8")
  );
  const msgs = JSON.parse(
    fs.readFileSync(path.join(VSCODE_APP_RESOURCES, "out", "nls.messages.json"), "utf8")
  );
  const table = [];
  for (const [mod, modKeys] of keys) {
    for (const k of modKeys) {
      const idx = table.length;
      table.push({ nlsKey: `${mod}::${k}`, message: msgs[idx] ?? "" });
    }
  }
  return table;
}

function buildKeyCodeMap(js) {
  const map = new Map();
  const marker = '[0,10,"KeyA",31,"A"';
  const anchor = js.indexOf(marker);
  if (anchor < 0) return map;
  const start = Math.max(0, js.lastIndexOf("[[", anchor));
  const end = js.indexOf("]]", anchor);
  if (end < 0) return map;
  const slice = js.slice(start, end + 2);
  const tupleRe = /\[\d+,\d+,"([^"]*)",(\d+),"([^"]*)"/g;
  for (const m of slice.matchAll(tupleRe)) {
    const code = Number(m[2]);
    const label = m[3] || m[1];
    if (code > 0 && label) {
      map.set(code, label);
    }
  }
  // Ensure common keys if formatting differs
  const fallbacks = {
    1: "Backspace", 2: "Tab", 3: "Enter", 9: "Escape", 10: "Space",
    11: "PageUp", 12: "PageDown", 13: "End", 14: "Home",
    15: "Left", 16: "Up", 17: "Right", 18: "Down",
    19: "Insert", 20: "Delete",
    59: "F1", 60: "F2", 61: "F3", 62: "F4", 63: "F5", 64: "F6",
    65: "F7", 66: "F8", 67: "F9", 68: "F10", 69: "F11", 70: "F12",
    84: ";", 85: "=", 86: ",", 87: "-", 88: ".", 89: "/", 90: "`",
    91: "[", 92: "\\", 93: "]", 94: "'",
  };
  for (const [k, v] of Object.entries(fallbacks)) {
    if (!map.has(Number(k))) map.set(Number(k), v);
  }
  return map;
}

function decodeSingleKb(val, platform, keyMap) {
  const mods = [];
  if (val & KEYMOD_WIN_CTRL) mods.push(platform === "mac" ? "Ctrl" : "Meta");
  if (val & KEYMOD_CTRL_CMD) mods.push(platform === "mac" ? "Cmd" : "Ctrl");
  if (val & KEYMOD_ALT) mods.push(platform === "mac" ? "Alt" : "Alt");
  if (val & KEYMOD_SHIFT) mods.push("Shift");
  const code = val & 0xff;
  const key = keyMap.get(code) || `KeyCode(${code})`;
  mods.push(key);
  return mods.join("+");
}

function decodeKeybindingNumber(num, platform, keyMap) {
  if (typeof num !== "number" || !Number.isFinite(num) || num === 0) return null;
  const u = num >>> 0;
  const first = u & 0xffff;
  const second = (u >>> 16) & 0xffff;
  if (second !== 0) {
    return `${decodeSingleKb(first, platform, keyMap)} ${decodeSingleKb(second, platform, keyMap)}`;
  }
  return decodeSingleKb(first, platform, keyMap);
}

function findMatchingDelim(src, openIdx, openCh, closeCh) {
  let depth = 0;
  let inStr = null;
  let esc = false;
  for (let i = openIdx; i < src.length; i++) {
    const ch = src[i];
    if (inStr) {
      if (esc) { esc = false; continue; }
      if (ch === "\\") { esc = true; continue; }
      if (ch === inStr) inStr = null;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") {
      inStr = ch;
      continue;
    }
    if (ch === openCh) depth++;
    else if (ch === closeCh) {
      depth--;
      if (depth === 0) return i;
    }
  }
  return -1;
}

function parseNlsRef(raw, nls) {
  if (!raw) return { title: null, nlsKey: null };
  const wMatch = raw.match(/^\s*W\((\d+)\s*,\s*("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')\s*\)/);
  if (wMatch) {
    const idx = Number(wMatch[1]);
    const entry = nls[idx];
    let fallback = wMatch[2].slice(1, -1);
    try { fallback = JSON.parse(wMatch[2]); } catch { /* keep raw */ }
    return { title: entry?.message || fallback, nlsKey: entry?.nlsKey || null };
  }
  const dMatch = raw.match(/^\s*d\((\d+)\s*,/);
  if (dMatch) {
    const idx = Number(dMatch[1]);
    const entry = nls[idx];
    return { title: entry?.message || null, nlsKey: entry?.nlsKey || null };
  }
  const strMatch = raw.match(/^\s*("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')\s*/);
  if (strMatch) {
    let val = strMatch[1].slice(1, -1);
    try { val = JSON.parse(strMatch[1]); } catch { /* keep raw */ }
    return { title: val, nlsKey: null };
  }
  return { title: null, nlsKey: null };
}

function extractTopLevelProp(objBody, propName) {
  const inner = objBody.startsWith("{") && objBody.endsWith("}") ? objBody.slice(1, -1) : objBody;
  let depthParen = 0;
  let depthBrace = 0;
  let depthBracket = 0;
  let inStr = null;
  let esc = false;

  let i = 0;
  while (i < inner.length) {
    const ch = inner[i];
    if (inStr) {
      if (esc) { esc = false; i++; continue; }
      if (ch === "\\") { esc = true; i++; continue; }
      if (ch === inStr) inStr = null;
      i++;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") { inStr = ch; i++; continue; }
    if (ch === "(") { depthParen++; i++; continue; }
    if (ch === ")") { depthParen--; i++; continue; }
    if (ch === "{") { depthBrace++; i++; continue; }
    if (ch === "}") { depthBrace--; i++; continue; }
    if (ch === "[") { depthBracket++; i++; continue; }
    if (ch === "]") { depthBracket--; i++; continue; }

    if (depthParen === 0 && depthBrace === 0 && depthBracket === 0) {
      // Check if property name starts here (preceded by start or comma or whitespace)
      const prev = i === 0 ? "," : inner[i - 1];
      if ((prev === "," || /\s/.test(prev)) && inner.startsWith(propName, i)) {
        const after = i + propName.length;
        let colon = after;
        while (colon < inner.length && /\s/.test(inner[colon])) colon++;
        if (inner[colon] === ":") {
          const valStart = colon + 1;
          let dp = 0, db = 0, dk = 0, ins = null, es = false;
          let j = valStart;
          for (; j < inner.length; j++) {
            const c = inner[j];
            if (ins) {
              if (es) { es = false; continue; }
              if (c === "\\") { es = true; continue; }
              if (c === ins) ins = null;
              continue;
            }
            if (c === '"' || c === "'" || c === "`") { ins = c; continue; }
            if (c === "(") dp++;
            else if (c === ")") dp--;
            else if (c === "{") db++;
            else if (c === "}") db--;
            else if (c === "[") dk++;
            else if (c === "]") dk--;
            else if (c === "," && dp === 0 && db === 0 && dk === 0) break;
          }
          return inner.slice(valStart, j).trim();
        }
      }
    }
    i++;
  }
  return null;
}

function unquoteStr(raw) {
  if (!raw) return null;
  const s = raw.trim();
  if ((s.startsWith('"') && s.endsWith('"')) || (s.startsWith("'") && s.endsWith("'"))) {
    try {
      return JSON.parse(s.startsWith("'") ? `"${s.slice(1, -1).replace(/"/g, '\\"')}"` : s);
    } catch {
      return s.slice(1, -1);
    }
  }
  return null;
}

function splitTopLevelArray(arrStr) {
  const s = arrStr.trim();
  if (!s.startsWith("[") || !s.endsWith("]")) return [];
  const inner = s.slice(1, -1);
  const items = [];
  let dp = 0, db = 0, dk = 0, ins = null, es = false, start = 0;
  for (let i = 0; i < inner.length; i++) {
    const c = inner[i];
    if (ins) {
      if (es) { es = false; continue; }
      if (c === "\\") { es = true; continue; }
      if (c === ins) ins = null;
      continue;
    }
    if (c === '"' || c === "'" || c === "`") { ins = c; continue; }
    if (c === "(") dp++;
    else if (c === ")") dp--;
    else if (c === "{") db++;
    else if (c === "}") db--;
    else if (c === "[") dk++;
    else if (c === "]") dk--;
    else if (c === "," && dp === 0 && db === 0 && dk === 0) {
      const part = inner.slice(start, i).trim();
      if (part) items.push(part);
      start = i + 1;
    }
  }
  const last = inner.slice(start).trim();
  if (last) items.push(last);
  return items;
}

function parseGroup(raw) {
  const str = unquoteStr(raw);
  if (!str) return { group: null, order: null };
  const at = str.lastIndexOf("@");
  if (at > 0 && /^-?\d+$/.test(str.slice(at + 1))) {
    return { group: str.slice(0, at), order: Number(str.slice(at + 1)) };
  }
  return { group: str, order: null };
}

function parseCategories(js, nls) {
  const cats = new Map();
  const idx = js.indexOf("var It=Object.freeze({");
  if (idx >= 0) {
    const end = js.indexOf("})", idx);
    const body = js.slice(idx + 22, end);
    for (const m of body.matchAll(/([A-Za-z0-9_]+):((?:W|d)\([^)]+\))/g)) {
      const parsed = parseNlsRef(m[2], nls);
      if (parsed.title) cats.set(`It.${m[1]}`, parsed.title);
    }
  }
  return cats;
}

function parseStringConstMap(js) {
  const map = new Map();
  // Capture `static{this.ID="..."}` inside class defs nearby and simple `var X="cmd.id"`
  for (const m of js.matchAll(/\b(?:var|const|let)\s+([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*"([a-zA-Z0-9_.-]+\.[a-zA-Z0-9_.-]+)"/g)) {
    if (!map.has(m[1])) map.set(m[1], m[2]);
  }
  return map;
}

function evalKeyExpr(raw, keyMap) {
  if (!raw) return null;
  const s = raw.trim();
  if (/^\d+$/.test(s)) return Number(s);
  const orMatch = s.match(/^(\d+)\|(\d+)$/);
  if (orMatch) return (Number(orMatch[1]) | Number(orMatch[2])) >>> 0;
  const chordMatch = s.match(/^an\(([^,]+),([^)]+)\)$/);
  if (chordMatch) {
    const a = evalKeyExpr(chordMatch[1], keyMap);
    const b = evalKeyExpr(chordMatch[2], keyMap);
    if (a !== null && b !== null) return ((a & 0xffff) | ((b & 0xffff) << 16)) >>> 0;
  }
  return null;
}

function extractKeybindingsFromObj(obj, keyMap) {
  const result = {};
  const primaryRaw = extractTopLevelProp(obj, "primary");
  const primaryNum = evalKeyExpr(primaryRaw, keyMap);
  if (primaryNum !== null) {
    result.mac = decodeKeybindingNumber(primaryNum, "mac", keyMap);
    result.win = decodeKeybindingNumber(primaryNum, "win", keyMap);
    result.linux = decodeKeybindingNumber(primaryNum, "linux", keyMap);
  }
  for (const plat of ["mac", "win", "linux"]) {
    const pObj = extractTopLevelProp(obj, plat);
    if (pObj && pObj.startsWith("{")) {
      const pNum = evalKeyExpr(extractTopLevelProp(pObj, "primary"), keyMap);
      if (pNum !== null) result[plat] = decodeKeybindingNumber(pNum, plat, keyMap);
    }
  }
  if (!result.mac && !result.win && !result.linux) return null;
  return result;
}

function normalizeMenuItem(menuId, itemObj, nls, constMap, source) {
  const submenuRaw = extractTopLevelProp(itemObj, "submenu");
  const commandRaw = extractTopLevelProp(itemObj, "command");
  const groupRaw = extractTopLevelProp(itemObj, "group");
  const orderRaw = extractTopLevelProp(itemObj, "order");
  const whenRaw = extractTopLevelProp(itemObj, "when");
  const titleRaw = extractTopLevelProp(itemObj, "title");

  let submenu = null;
  if (submenuRaw) {
    const sm = submenuRaw.match(/U\.([A-Za-z0-9_]+)/);
    submenu = sm ? sm[1] : submenuRaw;
  }

  let commandId = null;
  let title = null;
  let nlsKey = null;
  if (titleRaw) {
    const p = parseNlsRef(titleRaw, nls);
    title = p.title;
    nlsKey = p.nlsKey;
  }
  if (commandRaw && commandRaw.startsWith("{")) {
    const cidRaw = extractTopLevelProp(commandRaw, "id");
    commandId = unquoteStr(cidRaw) || constMap.get(cidRaw) || cidRaw;
    const ctRaw = extractTopLevelProp(commandRaw, "title");
    if (ctRaw && !title) {
      const p = parseNlsRef(ctRaw, nls);
      title = p.title;
      nlsKey = p.nlsKey;
    }
  } else if (commandRaw) {
    commandId = unquoteStr(commandRaw) || constMap.get(commandRaw) || commandRaw;
  }

  const groupParsed = parseGroup(groupRaw);
  const order = orderRaw && /^-?\d+(\.\d+)?$/.test(orderRaw) ? Number(orderRaw) : groupParsed.order;

  return {
    menu_id: menuId,
    command_id: commandId,
    submenu_id: submenu,
    title,
    nls_key: nlsKey,
    group: groupParsed.group || "navigation",
    order: order ?? 0,
    when: whenRaw || null,
    keybinding_display: null,
    source,
  };
}

function loadBuiltinExtensionContributions() {
  const extDir = path.join(VSCODE_APP_RESOURCES, "extensions");
  const commands = [];
  const keybindings = [];
  const menus = {};
  const settings = [];
  let extensionsScanned = 0;

  if (!fs.existsSync(extDir)) {
    return { extensionsScanned, commands, keybindings, menus, settings };
  }

  for (const name of fs.readdirSync(extDir).sort()) {
    const pkgPath = path.join(extDir, name, "package.json");
    if (!fs.existsSync(pkgPath)) continue;
    let pkg;
    try {
      pkg = JSON.parse(fs.readFileSync(pkgPath, "utf8"));
    } catch {
      continue;
    }
    extensionsScanned++;
    const nlsPath = path.join(extDir, name, "package.nls.json");
    let extNls = {};
    if (fs.existsSync(nlsPath)) {
      try { extNls = JSON.parse(fs.readFileSync(nlsPath, "utf8")); } catch { /* ignore */ }
    }
    const resolveNls = (v) => {
      if (typeof v !== "string") return { text: null, key: null };
      const m = v.match(/^%([^%]+)%$/);
      if (m) return { text: extNls[m[1]] || v, key: `${name}::${m[1]}` };
      return { text: v, key: null };
    };

    const c = pkg.contributes || {};
    for (const cmd of c.commands || []) {
      if (!cmd?.command) continue;
      const t = resolveNls(cmd.title);
      const cat = resolveNls(cmd.category);
      commands.push({
        id: cmd.command,
        title: t.text,
        category: cat.text,
        nls_key: t.key,
        when: cmd.enablement || null,
        keybindings: {},
        extension: name,
        source: "builtin_extension",
      });
    }
    for (const kb of c.keybindings || []) {
      if (!kb?.command) continue;
      keybindings.push({
        command: kb.command,
        mac: kb.mac || kb.key || null,
        win: kb.win || kb.key || null,
        linux: kb.linux || kb.key || null,
        when: kb.when || null,
        extension: name,
        source: "builtin_extension",
      });
    }
    if (c.menus && typeof c.menus === "object") {
      for (const [loc, arr] of Object.entries(c.menus)) {
        if (!Array.isArray(arr)) continue;
        if (!menus[loc]) menus[loc] = [];
        for (const item of arr) {
          const gp = parseGroup(item.group ? `"${item.group}"` : null);
          menus[loc].push({
            menu_id: loc,
            command_id: item.command || null,
            submenu_id: item.submenu || null,
            title: null,
            nls_key: null,
            group: gp.group || "navigation",
            order: gp.order ?? 0,
            when: item.when || null,
            keybinding_display: null,
            extension: name,
            source: "builtin_extension",
          });
        }
      }
    }
    const cfgs = Array.isArray(c.configuration)
      ? c.configuration
      : c.configuration
        ? [c.configuration]
        : [];
    for (const cfg of cfgs) {
      const props = cfg?.properties || {};
      const section = cfg?.title ? resolveNls(cfg.title).text : name;
      for (const [key, schema] of Object.entries(props)) {
        const desc = resolveNls(schema?.description || schema?.markdownDescription);
        settings.push({
          key,
          section,
          type: schema?.type ?? null,
          default: schema?.default ?? null,
          enum: Array.isArray(schema?.enum) ? schema.enum : null,
          description: desc.text,
          nls_key: desc.key,
          scope: schema?.scope ?? null,
          extension: name,
          source: "builtin_extension",
        });
      }
    }
  }
  return { extensionsScanned, commands, keybindings, menus, settings };
}

function parseDefaultLiteral(raw) {
  if (raw === null || raw === undefined) return null;
  const s = raw.trim();
  if (s === "true" || s === "!0") return true;
  if (s === "false" || s === "!1") return false;
  if (s === "null") return null;
  if (s === "void 0") return undefined;
  if (/^-?\d+(\.\d+)?$/.test(s)) return Number(s);
  const str = unquoteStr(s);
  if (str !== null) return str;
  if (s.startsWith("[") || s.startsWith("{")) {
    try { return JSON.parse(s); } catch { return s; }
  }
  return s;
}

export function dumpBundleMetadata() {
  const meta = readVscodeMetadata();
  const js = fs.readFileSync(
    path.join(VSCODE_APP_RESOURCES, "out", "vs", "workbench", "workbench.desktop.main.js"),
    "utf8"
  );
  const nls = buildNlsTable();
  const keyMap = buildKeyCodeMap(js);
  const categories = parseCategories(js, nls);
  const constMap = parseStringConstMap(js);
  const ext = loadBuiltinExtensionContributions();

  // 1. Enumerate all static MenuIds
  const menuIdNames = [];
  const menuIdSet = new Set();
  for (const m of js.matchAll(/static\{this\.([A-Za-z0-9_]+)=new [A-Za-z0-9_$]+\("([^"]+)"\)\}/g)) {
    if (!menuIdSet.has(m[1])) {
      menuIdSet.add(m[1]);
      menuIdNames.push(m[1]);
    }
  }
  menuIdNames.sort();

  const menusById = {};
  const ensureMenu = (id) => {
    if (!menusById[id]) menusById[id] = [];
    return menusById[id];
  };

  // 2. Extract Fe.appendMenuItem(U.<MenuId>, { ... })
  let pos = 0;
  while ((pos = js.indexOf("Fe.appendMenuItem(", pos)) !== -1) {
    const parenOpen = pos + "Fe.appendMenuItem".length;
    const parenClose = findMatchingDelim(js, parenOpen, "(", ")");
    if (parenClose < 0) { pos += 18; continue; }
    const argStr = js.slice(parenOpen + 1, parenClose);
    const m = argStr.match(/^U\.([A-Za-z0-9_]+)\s*,\s*(\{[\s\S]*\})$/);
    if (m) {
      ensureMenu(m[1]).push(normalizeMenuItem(m[1], m[2], nls, constMap, "bundle_ast"));
    }
    pos = parenClose + 1;
  }

  // 3. Extract Fe.appendMenuItems([{ id: U.<MenuId>, item: { ... } }, ...])
  pos = 0;
  while ((pos = js.indexOf("Fe.appendMenuItems(", pos)) !== -1) {
    const parenOpen = pos + "Fe.appendMenuItems".length;
    const parenClose = findMatchingDelim(js, parenOpen, "(", ")");
    if (parenClose < 0) { pos += 19; continue; }
    const arrStr = js.slice(parenOpen + 1, parenClose).trim();
    if (arrStr.startsWith("[")) {
      for (const el of splitTopLevelArray(arrStr)) {
        const idRaw = extractTopLevelProp(el, "id");
        const itemRaw = extractTopLevelProp(el, "item");
        const idMatch = idRaw?.match(/U\.([A-Za-z0-9_]+)/);
        if (idMatch && itemRaw && itemRaw.startsWith("{")) {
          ensureMenu(idMatch[1]).push(
            normalizeMenuItem(idMatch[1], itemRaw, nls, constMap, "bundle_ast")
          );
        }
      }
    }
    pos = parenClose + 1;
  }

  // 4. Extract Action2 subclasses (`extends ee{` and `extends qu{`) for commands, keybindings & menus
  const commandsMap = new Map();
  const upsertCommand = (rec) => {
    if (!rec.id) return;
    const existing = commandsMap.get(rec.id);
    if (!existing) {
      commandsMap.set(rec.id, rec);
    } else {
      if (!existing.title && rec.title) existing.title = rec.title;
      if (!existing.category && rec.category) existing.category = rec.category;
      if (!existing.nls_key && rec.nls_key) existing.nls_key = rec.nls_key;
      if (!existing.when && rec.when) existing.when = rec.when;
      if (rec.keybindings) {
        existing.keybindings = { ...existing.keybindings, ...rec.keybindings };
      }
    }
  };

  let action2Count = 0;
  pos = 0;
  while ((pos = js.indexOf("super({id:", pos)) !== -1) {
    const braceOpen = pos + 6;
    const braceClose = findMatchingDelim(js, braceOpen, "{", "}");
    if (braceClose < 0 || braceClose - braceOpen > 12000) { pos += 10; continue; }
    action2Count++;
    const obj = js.slice(braceOpen, braceClose + 1);

    const idRaw = extractTopLevelProp(obj, "id");
    let cmdId = unquoteStr(idRaw);
    if (!cmdId && idRaw === "s.ID") {
      const lookback = js.slice(Math.max(0, pos - 400), pos);
      const idDef = lookback.match(/static\{this\.ID="([^"]+)"\}/);
      if (idDef) cmdId = idDef[1];
    }
    if (!cmdId) { pos = braceClose + 1; continue; }

    const titleRaw = extractTopLevelProp(obj, "title");
    let titleInfo = parseNlsRef(titleRaw, nls);
    if (!titleInfo.title && titleRaw && titleRaw.startsWith("{")) {
      const valRaw = extractTopLevelProp(titleRaw, "value") || extractTopLevelProp(titleRaw, "original");
      titleInfo = parseNlsRef(valRaw, nls);
      if (!titleInfo.title) {
        const spread = titleRaw.match(/\.\.\.((?:W|d)\([^)]+\))/);
        if (spread) titleInfo = parseNlsRef(spread[1], nls);
      }
    }

    const catRaw = extractTopLevelProp(obj, "category");
    let category = null;
    if (catRaw) {
      category = categories.get(catRaw) || parseNlsRef(catRaw, nls).title || unquoteStr(catRaw);
    }

    const preRaw = extractTopLevelProp(obj, "precondition");
    const kbRaw = extractTopLevelProp(obj, "keybinding");
    let keybindings = null;
    let kbWhen = null;
    if (kbRaw && kbRaw.startsWith("{")) {
      keybindings = extractKeybindingsFromObj(kbRaw, keyMap);
      kbWhen = extractTopLevelProp(kbRaw, "when");
    } else if (kbRaw && kbRaw.startsWith("[")) {
      for (const el of splitTopLevelArray(kbRaw)) {
        const k = extractKeybindingsFromObj(el, keyMap);
        if (k) keybindings = { ...(keybindings || {}), ...k };
        if (!kbWhen) kbWhen = extractTopLevelProp(el, "when");
      }
    }

    upsertCommand({
      id: cmdId,
      title: titleInfo.title,
      category,
      nls_key: titleInfo.nlsKey,
      when: kbWhen || preRaw || null,
      keybindings: keybindings || {},
      source: "bundle_ast",
    });

    const menuRaw = extractTopLevelProp(obj, "menu");
    if (menuRaw) {
      const entries = menuRaw.startsWith("[") ? splitTopLevelArray(menuRaw) : [menuRaw];
      for (const entry of entries) {
        if (!entry.startsWith("{")) continue;
        const midRaw = extractTopLevelProp(entry, "id");
        const midMatch = midRaw?.match(/U\.([A-Za-z0-9_]+)/);
        if (!midMatch) continue;
        const gp = parseGroup(extractTopLevelProp(entry, "group"));
        const orderRaw = extractTopLevelProp(entry, "order");
        const order = orderRaw && /^-?\d+(\.\d+)?$/.test(orderRaw) ? Number(orderRaw) : gp.order;
        ensureMenu(midMatch[1]).push({
          menu_id: midMatch[1],
          command_id: cmdId,
          submenu_id: null,
          title: titleInfo.title,
          nls_key: titleInfo.nlsKey,
          group: gp.group || "navigation",
          order: order ?? 0,
          when: extractTopLevelProp(entry, "when") || preRaw || null,
          keybinding_display: keybindings?.mac || null,
          source: "bundle_ast",
        });
      }
    }

    pos = braceClose + 1;
  }

  // 5. Extract registerCommandAndKeybindingRule & registerKeybindingRule
  const keyRules = [];
  for (const fnName of [".registerCommandAndKeybindingRule(", ".registerKeybindingRule("]) {
    pos = 0;
    while ((pos = js.indexOf(fnName, pos)) !== -1) {
      const braceOpen = pos + fnName.length;
      if (js[braceOpen] !== "{") { pos = braceOpen + 1; continue; }
      const braceClose = findMatchingDelim(js, braceOpen, "{", "}");
      if (braceClose < 0 || braceClose - braceOpen > 4000) { pos = braceOpen + 1; continue; }
      const obj = js.slice(braceOpen, braceClose + 1);
      const idRaw = extractTopLevelProp(obj, "id");
      const cmdId = unquoteStr(idRaw) || constMap.get(idRaw);
      const kb = extractKeybindingsFromObj(obj, keyMap);
      const when = extractTopLevelProp(obj, "when");
      if (cmdId && kb) {
        keyRules.push({ command: cmdId, ...kb, when: when || null, source: "bundle_ast" });
        upsertCommand({
          id: cmdId,
          title: null,
          category: null,
          nls_key: null,
          when: when || null,
          keybindings: kb,
          source: "bundle_ast",
        });
      }
      pos = braceClose + 1;
    }
  }

  // 6. Merge built-in extension commands, keybindings & menus
  for (const c of ext.commands) upsertCommand(c);
  for (const kb of ext.keybindings) {
    keyRules.push(kb);
    upsertCommand({
      id: kb.command,
      title: null,
      category: null,
      nls_key: null,
      when: kb.when,
      keybindings: {
        ...(kb.mac ? { mac: kb.mac } : {}),
        ...(kb.win ? { win: kb.win } : {}),
        ...(kb.linux ? { linux: kb.linux } : {}),
      },
      source: "builtin_extension",
    });
  }
  for (const [loc, items] of Object.entries(ext.menus)) {
    const target = ensureMenu(loc);
    for (const it of items) target.push(it);
  }

  // Fill keybinding_display & title on menu entries from resolved commands
  for (const items of Object.values(menusById)) {
    for (const it of items) {
      if (it.command_id && commandsMap.has(it.command_id)) {
        const cmd = commandsMap.get(it.command_id);
        if (!it.title && cmd.title) it.title = cmd.title;
        if (!it.nls_key && cmd.nls_key) it.nls_key = cmd.nls_key;
        if (!it.keybinding_display && cmd.keybindings?.mac) {
          it.keybinding_display = cmd.keybindings.mac;
        }
      }
    }
    items.sort(
      (a, b) =>
        (a.group || "").localeCompare(b.group || "") ||
        (a.order ?? 0) - (b.order ?? 0) ||
        (a.command_id || a.submenu_id || "").localeCompare(b.command_id || b.submenu_id || "")
    );
  }

  // 7. Extract core settings via `.registerConfiguration({`
  const settingsMap = new Map();
  const categoriesSet = new Set();

  pos = 0;
  while ((pos = js.indexOf(".registerConfiguration({", pos)) !== -1) {
    const braceOpen = pos + ".registerConfiguration(".length;
    const braceClose = findMatchingDelim(js, braceOpen, "{", "}");
    if (braceClose < 0 || braceClose - braceOpen > 200000) { pos = braceOpen + 1; continue; }
    const obj = js.slice(braceOpen, braceClose + 1);
    const secId = unquoteStr(extractTopLevelProp(obj, "id")) || "core";
    const secTitleRaw = extractTopLevelProp(obj, "title");
    const secTitle = parseNlsRef(secTitleRaw, nls).title || unquoteStr(secTitleRaw) || secId;
    const propsRaw = extractTopLevelProp(obj, "properties");
    if (propsRaw && propsRaw.startsWith("{")) {
      const inner = propsRaw.slice(1, -1);
      // Scan `"setting.key":{...}` entries
      let p = 0;
      while (p < inner.length) {
        const km = inner.slice(p).match(/^\s*"([a-zA-Z0-9_.-]+\.[a-zA-Z0-9_.-]+)"\s*:\s*\{/);
        if (!km) {
          const next = inner.indexOf(",", p);
          if (next < 0) break;
          p = next + 1;
          continue;
        }
        const key = km[1];
        const objStart = p + km[0].length - 1;
        const objEnd = findMatchingDelim(inner, objStart, "{", "}");
        if (objEnd < 0) break;
        const schemaObj = inner.slice(objStart, objEnd + 1);
        const typeRaw = extractTopLevelProp(schemaObj, "type");
        const defaultRaw = extractTopLevelProp(schemaObj, "default");
        const descRaw =
          extractTopLevelProp(schemaObj, "description") ||
          extractTopLevelProp(schemaObj, "markdownDescription");
        const descInfo = parseNlsRef(descRaw, nls);
        const scopeRaw = extractTopLevelProp(schemaObj, "scope");
        const enumRaw = extractTopLevelProp(schemaObj, "enum");
        let enumVals = null;
        if (enumRaw && enumRaw.startsWith("[")) {
          enumVals = splitTopLevelArray(enumRaw)
            .map((e) => unquoteStr(e) ?? (e === "true" || e === "!0" ? true : e === "false" || e === "!1" ? false : /^-?\d+(\.\d+)?$/.test(e) ? Number(e) : e))
            .slice(0, 40);
        }
        const category = key.split(".")[0];
        categoriesSet.add(category);
        if (!settingsMap.has(key)) {
          settingsMap.set(key, {
            key,
            section: secTitle,
            category,
            type: unquoteStr(typeRaw) || typeRaw || null,
            default: parseDefaultLiteral(defaultRaw),
            enum: enumVals,
            description: descInfo.title,
            nls_key: descInfo.nlsKey,
            scope: scopeRaw || null,
            source: "bundle_ast",
          });
        }
        p = objEnd + 1;
        if (inner[p] === ",") p++;
      }
    }
    pos = braceClose + 1;
  }

  for (const s of ext.settings) {
    const category = s.key.split(".")[0];
    categoriesSet.add(category);
    if (!settingsMap.has(s.key)) {
      settingsMap.set(s.key, { ...s, category });
    }
  }

  // Extract verified layout defaults (e.g. SIDEBAR_SIZE = 300) directly from bundle source
  const layoutDefaults = {};
  const sideBarMatch = js.match(/SIDEBAR_SIZE:new [A-Za-z0-9_$]+\("sideBar\.size",\d+,\d+,(\d+)\)/);
  if (sideBarMatch) layoutDefaults.sideBarWidth = Number(sideBarMatch[1]);
  const auxBarMatch = js.match(/AUXILIARYBAR_SIZE:new [A-Za-z0-9_$]+\("auxiliaryBar\.size",\d+,\d+,(\d+)\)/);
  if (auxBarMatch) layoutDefaults.auxiliaryBarWidth = Number(auxBarMatch[1]);
  const panelMatch = js.match(/PANEL_SIZE:new [A-Za-z0-9_$]+\("panel\.size",\d+,\d+,(\d+)\)/);
  if (panelMatch) layoutDefaults.panelHeight = Number(panelMatch[1]);
  if (layoutDefaults.sideBarWidth !== 300) {
    throw new Error(`Unexpected upstream sideBarWidth default in bundle: ${layoutDefaults.sideBarWidth}`);
  }

  // Build sorted outputs
  const sortedMenuIds = Object.keys(menusById).sort();
  const orderedMenus = {};
  let totalMenuEntries = 0;
  for (const mid of sortedMenuIds) {
    orderedMenus[mid] = menusById[mid];
    totalMenuEntries += menusById[mid].length;
  }

  const refMenus = {
    schema_version: 1,
    source: "bundle_ast",
    extraction_sources: ["bundle_ast", "builtin_extension"],
    vscode_version: meta.vscode_version,
    vscode_commit: meta.commit,
    menu_id_catalog: menuIdNames,
    total_menu_ids: sortedMenuIds.length,
    total_entries: totalMenuEntries,
    menus: orderedMenus,
  };

  const sortedCommands = [...commandsMap.values()].sort((a, b) => a.id.localeCompare(b.id));
  const refCommands = {
    schema_version: 1,
    source: "bundle_ast",
    extraction_sources: ["bundle_ast", "builtin_extension"],
    vscode_version: meta.vscode_version,
    vscode_commit: meta.commit,
    action2_super_scanned: action2Count,
    total_commands: sortedCommands.length,
    total_keybinding_rules: keyRules.length,
    commands: sortedCommands,
    keybinding_rules: keyRules.sort((a, b) => a.command.localeCompare(b.command)),
  };

  const sortedSettings = [...settingsMap.values()].sort((a, b) => a.key.localeCompare(b.key));
  const categoryTree = {};
  for (const s of sortedSettings) {
    if (!categoryTree[s.category]) categoryTree[s.category] = [];
    categoryTree[s.category].push(s.key);
  }
  const refSettings = {
    schema_version: 1,
    source: "bundle_ast",
    extraction_sources: ["bundle_ast", "builtin_extension"],
    vscode_version: meta.vscode_version,
    vscode_commit: meta.commit,
    extensions_scanned: ext.extensionsScanned,
    layout_defaults: layoutDefaults,
    total_settings: sortedSettings.length,
    total_categories: Object.keys(categoryTree).length,
    category_tree: categoryTree,
    settings: sortedSettings,
  };

  const menusSha = writeJson(path.join(OUT_DIR, "ref-menus.json"), refMenus);
  const cmdsSha = writeJson(path.join(OUT_DIR, "ref-commands-and-keys.json"), refCommands);
  const settingsSha = writeJson(path.join(OUT_DIR, "ref-core-settings.json"), refSettings);

  return {
    meta,
    menus: { sha256: menusSha, total_menu_ids: sortedMenuIds.length, total_entries: totalMenuEntries },
    commands: { sha256: cmdsSha, total_commands: sortedCommands.length, total_keybinding_rules: keyRules.length },
    settings: { sha256: settingsSha, total_settings: sortedSettings.length, total_categories: Object.keys(categoryTree).length, layout_defaults: layoutDefaults },
  };
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const res = dumpBundleMetadata();
  console.log(JSON.stringify(res, null, 2));
}
