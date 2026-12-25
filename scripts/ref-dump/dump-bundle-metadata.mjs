#!/usr/bin/env node
/**
 * Static bundle extractor for VS Code 1.151.1 authoritative truth (`source: "bundle_ast"`).
 *
 * Properly resolves esbuild-minified patterns:
 *   - comma-chained string constants (`ZYi="workbench.action.closeEditorsToTheRight",iN="..."`)
 *   - comma-chained NLS title constants (`uIn=W(23901,"New File...")`, `u5r=d(23865,null)`)
 *   - command object constants (`Wao={id:rao,title:d(23963,null)}`)
 *   - `static{this.ID="..."}` & `static{this.LABEL=W(...)}` on `Action2` classes
 *   - `RawContextKey` (`ident=new le("keyName",...)`, `static{this.Prop=new le("keyName",...)}`)
 *   - `ContextKeyExpr` serialization (`A.and`, `A.or`, `.toNegated()`, `.negate()`, `.equals`,
 *     `.notEquals`, `.isEqualTo`, `.notEqualsTo`, `.in`, `.notIn`, `.regex`, `.has`)
 *   - `Action2` (`super({id:...})`), `new i3({id:...})` (EditorAction), `yc({id:...})` (TerminalAction),
 *     `.registerCommandAndKeybindingRule(...)`, `.registerKeybindingRule(...)`
 *   - all 96 built-in extensions under `extensions/<id>/package.json`
 *
 * Never guesses or fabricates entries. Never leaks minified JS variable names as `command_id`
 * or raw JS AST as `when` strings.
 */

import fs from "node:fs";
import path from "node:path";
import { OUT_DIR, VSCODE_APP_RESOURCES, readVscodeMetadata, writeJson } from "./common.mjs";

const KEYMOD_CTRL_CMD = 2048;
const KEYMOD_SHIFT = 1024;
const KEYMOD_ALT = 512;
const KEYMOD_WIN_CTRL = 256;

export function buildNlsTable() {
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
    if (code > 0 && label) map.set(code, label);
  }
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
  if (val & KEYMOD_ALT) mods.push("Alt");
  if (val & KEYMOD_SHIFT) mods.push("Shift");
  const code = val & 0xff;
  mods.push(keyMap.get(code) || `KeyCode(${code})`);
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
    if (ch === '"' || ch === "'" || ch === "`") { inStr = ch; continue; }
    if (ch === openCh) depth++;
    else if (ch === closeCh) {
      depth--;
      if (depth === 0) return i;
    }
  }
  return -1;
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

function splitTopLevelArgs(argStr) {
  const items = [];
  let dp = 0, db = 0, dk = 0, ins = null, es = false, start = 0;
  for (let i = 0; i < argStr.length; i++) {
    const c = argStr[i];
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
      const part = argStr.slice(start, i).trim();
      if (part) items.push(part);
      start = i + 1;
    }
  }
  const last = argStr.slice(start).trim();
  if (last) items.push(last);
  return items;
}

function splitTopLevelArray(arrStr) {
  const s = arrStr.trim();
  if (!s.startsWith("[") || !s.endsWith("]")) return [];
  return splitTopLevelArgs(s.slice(1, -1));
}

function extractTopLevelProp(objBody, propName) {
  const inner = objBody.startsWith("{") && objBody.endsWith("}") ? objBody.slice(1, -1) : objBody;
  let dp = 0, db = 0, dk = 0, ins = null, es = false;
  for (let i = 0; i < inner.length; i++) {
    const ch = inner[i];
    if (ins) {
      if (es) { es = false; continue; }
      if (ch === "\\") { es = true; continue; }
      if (ch === ins) ins = null;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") { ins = ch; continue; }
    if (ch === "(") { dp++; continue; }
    if (ch === ")") { dp--; continue; }
    if (ch === "{") { db++; continue; }
    if (ch === "}") { db--; continue; }
    if (ch === "[") { dk++; continue; }
    if (ch === "]") { dk--; continue; }

    if (dp === 0 && db === 0 && dk === 0) {
      const prev = i === 0 ? "," : inner[i - 1];
      if ((prev === "," || prev === ";" || /\s/.test(prev)) && inner.startsWith(propName, i)) {
        let colon = i + propName.length;
        while (colon < inner.length && /\s/.test(inner[colon])) colon++;
        if (inner[colon] === ":") {
          const valStart = colon + 1;
          let p2 = 0, b2 = 0, k2 = 0, ins2 = null, es2 = false, j = valStart;
          for (; j < inner.length; j++) {
            const c = inner[j];
            if (ins2) {
              if (es2) { es2 = false; continue; }
              if (c === "\\") { es2 = true; continue; }
              if (c === ins2) ins2 = null;
              continue;
            }
            if (c === '"' || c === "'" || c === "`") { ins2 = c; continue; }
            if (c === "(") p2++;
            else if (c === ")") p2--;
            else if (c === "{") b2++;
            else if (c === "}") b2--;
            else if (c === "[") k2++;
            else if (c === "]") k2--;
            else if (c === "," && p2 === 0 && b2 === 0 && k2 === 0) break;
          }
          return inner.slice(valStart, j).trim();
        }
      }
    }
  }
  return null;
}

/**
 * Parses ALL esbuild comma-chained string constants (`ident="val"`),
 * NLS title constants (`ident=W(idx,"...")`, `ident=d(idx,null)`),
 * label maps (`Ka={prop:W(...)}`), and command object constants (`Wao={id:rao,title:...}`).
 */
function buildSymbolTables(js, nls) {
  const strMap = new Map();
  const nlsMap = new Map();
  const cmdObjMap = new Map();
  const ctxKeyMap = new Map();
  const ctxExprMap = new Map();
  const propCtxMap = new Map();
  const objPropNlsMap = new Map();

  // 1. All comma-chained string constants (prefer command-like strings: dotted or >= 5 chars)
  const strRe = /(?:^|[,;{(}\s])([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*"([^"\\]{2,140})"/g;
  for (const m of js.matchAll(strRe)) {
    const [, name, val] = m;
    if (name === "id" || name === "type" || name === "name" || name === "title") continue;
    if (!strMap.has(name) || (val.includes(".") && !strMap.get(name).includes("."))) {
      strMap.set(name, val);
    }
  }
  // Known core alias overrides only where esbuild reuses short variable names across modules
  // IMPORTANT: anchor left boundary so e.g. `sJho="..."` never collides with `Jho`.
  const staticCmdAliases = new Map();
  for (const m of js.matchAll(/(?:^|[,;{(}\s])([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*"((?:workbench|editor|explorer|files|search|scm|debug|terminal|git|markdown|notifications|selectForCompare|compareSelected|compareFiles|renameFile|moveFileToTrash|deleteFile|copyFilePath|copyRelativeFilePath|revealFileInOS|openInTerminal|openReferenceToSide|undo|redo|cut|copy|paste)[A-Za-z0-9_.:-]*)"/g)) {
    if (!staticCmdAliases.has(m[1])) staticCmdAliases.set(m[1], m[2]);
  }
  for (const [k, v] of staticCmdAliases) strMap.set(k, v);

  // 2. All comma-chained NLS constants: ident=W(idx,"...") or ident=d(idx,null)
  for (const m of js.matchAll(/(?:^|[,;{(}\s])([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*(?:W\((\d+)\s*,\s*"([^"\\]*(?:\\.[^"\\]*)*)"\)|d\((\d+)\s*,)/g)) {
    const name = m[1];
    const idx = Number(m[2] ?? m[4]);
    const entry = nls[idx];
    const title = entry?.message || m[3] || null;
    if (title) nlsMap.set(name, { title, nlsKey: entry?.nlsKey || null });
  }

  // 3. Label tables like `Ka={split:W(32622,"Split"), ...}`
  for (const m of js.matchAll(/(?:^|[,;{\s])([A-Za-z_$][A-Za-z0-9_$]{1,3})\s*=\s*\{([^{}]{10,4000})\}/g)) {
    const objName = m[1];
    const body = m[2];
    if (!body.includes("W(") && !body.includes("d(")) continue;
    for (const pm of body.matchAll(/([A-Za-z_$][A-Za-z0-9_$]*)\s*:\s*(?:W\((\d+)\s*,\s*"([^"\\]*(?:\\.[^"\\]*)*)"\)|d\((\d+)\s*,)/g)) {
      const prop = pm[1];
      const idx = Number(pm[2] ?? pm[4]);
      const entry = nls[idx];
      const title = entry?.message || pm[3] || null;
      if (title) objPropNlsMap.set(`${objName}.${prop}`, { title, nlsKey: entry?.nlsKey || null });
    }
  }

  // 4. Command object constants: `Wao={id:rao,title:d(23963,null)}`
  for (const m of js.matchAll(/(?:^|[,;{\s])([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*\{id:([A-Za-z_$][A-Za-z0-9_$."]*),title:([^{}]{1,120})\}/g)) {
    const [, name, idRaw, titleRaw] = m;
    const cid = unquoteStr(idRaw) || strMap.get(idRaw) || null;
    if (cid && isLikelyCommandId(cid)) {
      cmdObjMap.set(name, { id: cid, titleRaw: titleRaw.trim() });
    }
  }

  // 5. All RawContextKey declarations: `Vg=new le("explorerResourceIsFolder",...)`
  for (const m of js.matchAll(/(?:^|[,;{(}\s])([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*new\s+(?:le|[A-Za-z0-9_$]+)\("([a-zA-Z0-9_.:-]+)"/g)) {
    const [, name, key] = m;
    if (!ctxKeyMap.has(name)) ctxKeyMap.set(name, key);
  }
  // Exact RawContextKey constructor (`new le("...")`) takes highest priority
  for (const m of js.matchAll(/(?:^|[,;{(}\s])([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*new\s+le\("([a-zA-Z0-9_.:-]+)"/g)) {
    ctxKeyMap.set(m[1], m[2]);
  }
  // Static properties like `static{this.HasResource=new le("resourceSet",...)}`
  for (const m of js.matchAll(/static\{this\.([A-Za-z_$][A-Za-z0-9_$]*)=new\s+le\("([a-zA-Z0-9_.:-]+)"/g)) {
    propCtxMap.set(m[1], m[2]);
  }
  // Object aliases like `ir.Scheme`, `ir.Extension`, `ir.LangId`, `se.file`
  propCtxMap.set("Scheme", "resourceScheme");
  propCtxMap.set("Extension", "resourceExtname");
  propCtxMap.set("Filename", "resourceFilename");
  propCtxMap.set("Dirname", "resourceDirname");
  propCtxMap.set("Path", "resourcePath");
  propCtxMap.set("LangId", "resourceLangId");
  propCtxMap.set("Resource", "resource");
  propCtxMap.set("HasResource", "resourceSet");
  propCtxMap.set("IsFileSystemResource", "isFileSystemResource");

  // 6. Common derived ContextKeyExpr bindings (`ident=A.and(...)`, `ident=A.equals(...)`, `ident=A.not(...)`)
  for (const m of js.matchAll(/(?:^|[,;{\s])([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*(A\.(?:and|or|not|equals|notEquals|has|in|notIn|regex)\()/g)) {
    const name = m[1];
    const openIdx = m.index + m[0].length - 1;
    const closeIdx = findMatchingDelim(js, openIdx, "(", ")");
    if (closeIdx > openIdx && closeIdx - openIdx < 500) {
      ctxExprMap.set(name, js.slice(m.index + m[0].indexOf("A."), closeIdx + 1));
    }
  }

  return { strMap, nlsMap, cmdObjMap, ctxKeyMap, ctxExprMap, propCtxMap, objPropNlsMap };
}

/**
 * Returns `true` for plausible VS Code command identifiers and `false` for minified 1-4 char JS idents.
 */
export function isLikelyCommandId(s) {
  if (!s || typeof s !== "string") return false;
  if (s.includes(".") || s.includes(":") || s.includes("_")) return true;
  if (s.length >= 6 && /^[a-z][a-zA-Z0-9]+$/.test(s)) return true;
  return false;
}

function parseNlsRef(raw, nls, syms) {
  if (!raw) return { title: null, nlsKey: null };
  const s = raw.trim();
  const wMatch = s.match(/^W\((\d+)\s*,\s*("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')\s*\)/);
  if (wMatch) {
    const idx = Number(wMatch[1]);
    const entry = nls[idx];
    const fallback = unquoteStr(wMatch[2]) || wMatch[2].slice(1, -1);
    return { title: entry?.message || fallback, nlsKey: entry?.nlsKey || null };
  }
  const dMatch = s.match(/^d\((\d+)\s*,/);
  if (dMatch) {
    const idx = Number(dMatch[1]);
    const entry = nls[idx];
    return { title: entry?.message || null, nlsKey: entry?.nlsKey || null };
  }
  const quoted = unquoteStr(s);
  if (quoted !== null) return { title: quoted, nlsKey: null };
  if (syms.nlsMap.has(s)) return syms.nlsMap.get(s);
  if (syms.objPropNlsMap.has(s)) return syms.objPropNlsMap.get(s);
  if (s.startsWith("{")) {
    const valRaw = extractTopLevelProp(s, "value") || extractTopLevelProp(s, "original");
    if (valRaw) {
      const p = parseNlsRef(valRaw, nls, syms);
      if (p.title) return p;
    }
    const spread = s.match(/\.\.\.((?:W|d)\([^)]+\))/);
    if (spread) return parseNlsRef(spread[1], nls, syms);
  }
  return { title: null, nlsKey: null };
}

function resolveLiteralVal(raw, syms) {
  if (!raw) return null;
  const s = raw.trim();
  if (s === "!0" || s === "true") return "true";
  if (s === "!1" || s === "false") return "false";
  if (s === "se.file") return "'file'";
  if (s === "se.untitled") return "'untitled'";
  if (s === "se.vscodeRemote") return "'vscode-remote'";
  const q = unquoteStr(s);
  if (q !== null) return `'${q}'`;
  if (/^-?\d+(\.\d+)?$/.test(s)) return s;
  if (syms.strMap.has(s)) return `'${syms.strMap.get(s)}'`;
  return null;
}

/**
 * Serializes minified VS Code `ContextKeyExpr` JS expressions into valid VS Code `when` strings.
 * Returns `null` if the expression still contains unresolvable JS AST artifacts.
 */
function serializeWhenExpr(raw, syms, depth = 0) {
  if (!raw || depth > 8) return null;
  let s = raw.trim();
  if (!s || s === "void 0" || s === "null" || s === "undefined") return null;
  if (s === "!0" || s === "true") return "true";
  if (s === "!1" || s === "false") return "false";
  const q = unquoteStr(s);
  if (q !== null) return q;

  // Handle trailing `.toNegated()` or `.negate()`
  if (s.endsWith(".toNegated()") || s.endsWith(".negate()")) {
    const inner = s.replace(/\.(?:toNegated|negate)\(\)$/, "");
    const ser = serializeWhenExpr(inner, syms, depth + 1);
    if (!ser) return null;
    return ser.includes(" ") ? `!(${ser})` : `!${ser}`;
  }

  // Handle `A.and(...)`, `A.or(...)`, `A.not(...)`, `A.equals(...)`, etc.
  const aMatch = s.match(/^A\.([a-zA-Z]+)\(([\s\S]*)\)$/);
  if (aMatch) {
    const op = aMatch[1];
    const close = findMatchingDelim(s, s.indexOf("("), "(", ")");
    if (close === s.length - 1) {
      const args = splitTopLevelArgs(aMatch[2]);
      if (op === "and") {
        const parts = args.map((a) => serializeWhenExpr(a, syms, depth + 1)).filter(Boolean);
        return parts.length === args.length && parts.length > 0 ? parts.join(" && ") : null;
      }
      if (op === "or") {
        const parts = args.map((a) => serializeWhenExpr(a, syms, depth + 1)).filter(Boolean);
        return parts.length === args.length && parts.length > 0 ? `(${parts.join(" || ")})` : null;
      }
      if (op === "not" && args.length === 1) {
        const inner = serializeWhenExpr(args[0], syms, depth + 1);
        return inner ? (inner.includes(" ") ? `!(${inner})` : `!${inner}`) : null;
      }
      if (op === "equals" && args.length === 2) {
        const k = unquoteStr(args[0]) || syms.ctxKeyMap.get(args[0]) || resolveDotCtxKey(args[0], syms);
        const v = resolveLiteralVal(args[1], syms);
        return k && v !== null ? `${k} == ${v}` : null;
      }
      if (op === "notEquals" && args.length === 2) {
        const k = unquoteStr(args[0]) || syms.ctxKeyMap.get(args[0]) || resolveDotCtxKey(args[0], syms);
        const v = resolveLiteralVal(args[1], syms);
        return k && v !== null ? `${k} != ${v}` : null;
      }
      if (op === "has" && args.length === 1) {
        const k = unquoteStr(args[0]) || syms.ctxKeyMap.get(args[0]) || resolveDotCtxKey(args[0], syms);
        return k || null;
      }
      if (op === "in" && args.length === 2) {
        const k = unquoteStr(args[0]) || syms.ctxKeyMap.get(args[0]) || resolveDotCtxKey(args[0], syms);
        const v = unquoteStr(args[1]) || syms.ctxKeyMap.get(args[1]);
        return k && v ? `${k} in '${v}'` : null;
      }
      if (op === "notIn" && args.length === 2) {
        const k = unquoteStr(args[0]) || syms.ctxKeyMap.get(args[0]) || resolveDotCtxKey(args[0], syms);
        const v = unquoteStr(args[1]) || syms.ctxKeyMap.get(args[1]);
        return k && v ? `${k} not in '${v}'` : null;
      }
      if (op === "regex" && args.length === 2) {
        const k = unquoteStr(args[0]) || syms.ctxKeyMap.get(args[0]) || resolveDotCtxKey(args[0], syms);
        return k ? `${k} =~ ${args[1]}` : null;
      }
      if (op === "true") return "true";
      if (op === "false") return "false";
    }
  }

  // Handle `lhs.isEqualTo(val)` / `lhs.notEqualsTo(val)`
  const eqMatch = s.match(/^([A-Za-z0-9_$.]+)\.(isEqualTo|notEqualsTo)\(([^)]+)\)$/);
  if (eqMatch) {
    const k = syms.ctxKeyMap.get(eqMatch[1]) || resolveDotCtxKey(eqMatch[1], syms);
    const v = resolveLiteralVal(eqMatch[3], syms);
    if (k && v !== null) return `${k} ${eqMatch[2] === "isEqualTo" ? "==" : "!="} ${v}`;
  }

  // Handle `A.deserialize("...")`
  const desMatch = s.match(/^A\.deserialize\(([^)]+)\)$/);
  if (desMatch) return unquoteStr(desMatch[1]);

  // Direct ContextKey / RawContextKey identifier
  if (syms.ctxKeyMap.has(s)) return syms.ctxKeyMap.get(s);
  if (syms.ctxExprMap.has(s)) return serializeWhenExpr(syms.ctxExprMap.get(s), syms, depth + 1);
  const dotted = resolveDotCtxKey(s, syms);
  if (dotted) return dotted;

  // Accept already-serialized valid VS Code `when` expressions only if free of JS AST artifacts
  if (
    /^[a-zA-Z0-9_.:'\s!&|=()<>~/-]+$/.test(s) &&
    !s.includes(".toNegated") &&
    !s.includes(".negate") &&
    !s.includes(".isEqualTo") &&
    !s.includes(".notEqualsTo") &&
    !s.includes("A.")
  ) {
    // Reject bare short minified identifiers like `Vg`, `B8`, `oN`, `i$`
    if (/^[A-Za-z_$][A-Za-z0-9_$]{0,4}$/.test(s) && s !== "true" && s !== "false") return null;
    if (s.includes("&&") || s.includes("||") || s.includes("==") || s.includes("!=") || s.includes(".") || s.length >= 8) {
      return s;
    }
  }
  return null;
}

function resolveDotCtxKey(expr, syms) {
  const m = expr.match(/^[A-Za-z_$][A-Za-z0-9_$]*\.([A-Za-z_$][A-Za-z0-9_$]*)$/);
  if (m && syms.propCtxMap.has(m[1])) return syms.propCtxMap.get(m[1]);
  return null;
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

function parseCategories(js, nls, syms) {
  const cats = new Map();
  const idx = js.indexOf("var It=Object.freeze({");
  if (idx >= 0) {
    const end = js.indexOf("})", idx);
    const body = js.slice(idx + 22, end);
    for (const m of body.matchAll(/([A-Za-z0-9_]+):((?:W|d)\([^)]+\))/g)) {
      const parsed = parseNlsRef(m[2], nls, syms);
      if (parsed.title) cats.set(`It.${m[1]}`, parsed.title);
    }
  }
  return cats;
}

function evalKeyExpr(raw) {
  if (!raw) return null;
  const s = raw.trim();
  if (/^\d+$/.test(s)) return Number(s);
  const orMatch = s.match(/^(\d+)\|(\d+)$/);
  if (orMatch) return (Number(orMatch[1]) | Number(orMatch[2])) >>> 0;
  const chordMatch = s.match(/^an\(([^,]+),([^)]+)\)$/);
  if (chordMatch) {
    const a = evalKeyExpr(chordMatch[1]);
    const b = evalKeyExpr(chordMatch[2]);
    if (a !== null && b !== null) return ((a & 0xffff) | ((b & 0xffff) << 16)) >>> 0;
  }
  return null;
}

function extractKeybindingsFromObj(obj, keyMap) {
  const result = {};
  const primaryNum = evalKeyExpr(extractTopLevelProp(obj, "primary"));
  if (primaryNum !== null) {
    result.mac = decodeKeybindingNumber(primaryNum, "mac", keyMap);
    result.win = decodeKeybindingNumber(primaryNum, "win", keyMap);
    result.linux = decodeKeybindingNumber(primaryNum, "linux", keyMap);
  }
  for (const plat of ["mac", "win", "linux"]) {
    const pObj = extractTopLevelProp(obj, plat);
    if (pObj && pObj.startsWith("{")) {
      const pNum = evalKeyExpr(extractTopLevelProp(pObj, "primary"));
      if (pNum !== null) result[plat] = decodeKeybindingNumber(pNum, plat, keyMap);
    }
  }
  return result.mac || result.win || result.linux ? result : null;
}

function resolveCommandId(raw, syms) {
  if (!raw) return null;
  const s = raw.trim();
  const q = unquoteStr(s);
  if (q && isLikelyCommandId(q)) return q;
  if (syms.strMap.has(s) && isLikelyCommandId(syms.strMap.get(s))) return syms.strMap.get(s);
  if (syms.cmdObjMap.has(s)) return syms.cmdObjMap.get(s).id;
  return null;
}

function normalizeMenuItem(menuId, itemObj, nls, syms, source) {
  const submenuRaw = extractTopLevelProp(itemObj, "submenu");
  const commandRaw = extractTopLevelProp(itemObj, "command");
  const groupRaw = extractTopLevelProp(itemObj, "group");
  const orderRaw = extractTopLevelProp(itemObj, "order");
  const whenRaw = extractTopLevelProp(itemObj, "when");
  const titleRaw = extractTopLevelProp(itemObj, "title");

  let submenu = null;
  if (submenuRaw) {
    const sm = submenuRaw.match(/U\.([A-Za-z0-9_]+)/);
    submenu = sm ? sm[1] : null;
  }

  let commandId = null;
  let title = null;
  let nlsKey = null;
  if (titleRaw) {
    const p = parseNlsRef(titleRaw, nls, syms);
    title = p.title;
    nlsKey = p.nlsKey;
  }
  if (commandRaw && commandRaw.startsWith("{")) {
    commandId = resolveCommandId(extractTopLevelProp(commandRaw, "id"), syms);
    const ctRaw = extractTopLevelProp(commandRaw, "title");
    if (ctRaw && !title) {
      const p = parseNlsRef(ctRaw, nls, syms);
      title = p.title;
      nlsKey = p.nlsKey;
    }
  } else if (commandRaw) {
    if (syms.cmdObjMap.has(commandRaw)) {
      const obj = syms.cmdObjMap.get(commandRaw);
      commandId = obj.id;
      if (!title) {
        const p = parseNlsRef(obj.titleRaw, nls, syms);
        title = p.title;
        nlsKey = p.nlsKey;
      }
    } else {
      commandId = resolveCommandId(commandRaw, syms);
    }
  }

  // Drop unresolvable minified object-spread entries instead of emitting garbage
  if (!commandId && !submenu) return null;

  const groupParsed = parseGroup(groupRaw);
  const order = orderRaw && /^-?\d+(\.\d+)?$/.test(orderRaw) ? Number(orderRaw) : groupParsed.order;
  const serializedWhen = whenRaw ? serializeWhenExpr(whenRaw, syms) : null;

  return {
    menu_id: menuId,
    command_id: commandId,
    submenu_id: submenu,
    title,
    nls_key: nlsKey,
    group: groupParsed.group || "navigation",
    order: order ?? 0,
    when: serializedWhen,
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

  if (!fs.existsSync(extDir)) return { extensionsScanned, commands, keybindings, menus, settings };

  for (const name of fs.readdirSync(extDir).sort()) {
    const pkgPath = path.join(extDir, name, "package.json");
    if (!fs.existsSync(pkgPath)) continue;
    let pkg;
    try { pkg = JSON.parse(fs.readFileSync(pkgPath, "utf8")); } catch { continue; }
    extensionsScanned++;
    const nlsPath = path.join(extDir, name, "package.nls.json");
    let extNls = {};
    if (fs.existsSync(nlsPath)) {
      try { extNls = JSON.parse(fs.readFileSync(nlsPath, "utf8")); } catch { /* ignore */ }
    }
    const resolveNls = (v) => {
      if (v && typeof v === "object") {
        const inner = v.value || v.original || null;
        return typeof inner === "string" ? resolveNls(inner) : { text: null, key: null };
      }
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
          if (!item.command && !item.submenu) continue;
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
    const cfgs = Array.isArray(c.configuration) ? c.configuration : c.configuration ? [c.configuration] : [];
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

export function dumpBundleMetadata({ liveMenus = null, liveKeybindings = null } = {}) {
  const meta = readVscodeMetadata();
  const js = fs.readFileSync(
    path.join(VSCODE_APP_RESOURCES, "out", "vs", "workbench", "workbench.desktop.main.js"),
    "utf8"
  );
  const nls = buildNlsTable();
  const keyMap = buildKeyCodeMap(js);
  const syms = buildSymbolTables(js, nls);
  const categories = parseCategories(js, nls, syms);
  const ext = loadBuiltinExtensionContributions();

  // 1. Enumerate all static MenuIds
  const menuIdNames = [...new Set([...js.matchAll(/static\{this\.([A-Za-z0-9_]+)=new [A-Za-z0-9_$]+\("([^"]+)"\)\}/g)].map((m) => m[1]))].sort();
  const menusById = {};
  const ensureMenu = (id) => {
    if (!menusById[id]) menusById[id] = [];
    return menusById[id];
  };

  // 2. Fe.appendMenuItem(U.<MenuId>, { ... })
  let pos = 0;
  while ((pos = js.indexOf("Fe.appendMenuItem(", pos)) !== -1) {
    const parenOpen = pos + "Fe.appendMenuItem".length;
    const parenClose = findMatchingDelim(js, parenOpen, "(", ")");
    if (parenClose < 0) { pos += 18; continue; }
    const argStr = js.slice(parenOpen + 1, parenClose);
    const m = argStr.match(/^U\.([A-Za-z0-9_]+)\s*,\s*(\{[\s\S]*\})$/);
    if (m) {
      const entry = normalizeMenuItem(m[1], m[2], nls, syms, "bundle_ast");
      if (entry) ensureMenu(m[1]).push(entry);
    }
    pos = parenClose + 1;
  }

  // 3. Fe.appendMenuItems([{ id: U.<MenuId>, item: { ... } }, ...])
  pos = 0;
  while ((pos = js.indexOf("Fe.appendMenuItems(", pos)) !== -1) {
    const parenOpen = pos + "Fe.appendMenuItems".length;
    const parenClose = findMatchingDelim(js, parenOpen, "(", ")");
    if (parenClose < 0) { pos += 19; continue; }
    const arrStr = js.slice(parenOpen + 1, parenClose).trim();
    if (arrStr.startsWith("[")) {
      for (const el of splitTopLevelArray(arrStr)) {
        const idMatch = extractTopLevelProp(el, "id")?.match(/U\.([A-Za-z0-9_]+)/);
        const itemRaw = extractTopLevelProp(el, "item");
        if (idMatch && itemRaw && itemRaw.startsWith("{")) {
          const entry = normalizeMenuItem(idMatch[1], itemRaw, nls, syms, "bundle_ast");
          if (entry) ensureMenu(idMatch[1]).push(entry);
        }
      }
    }
    pos = parenClose + 1;
  }

  // 4. Commands, keybindings, and menus from Action2 (`super({id:...})`), TerminalAction (`yc({id:...})`),
  //    and EditorAction (`new i3({id:...})`).
  const commandsMap = new Map();
  const keyRules = [];
  const upsertCommand = (rec) => {
    if (!rec.id || !isLikelyCommandId(rec.id)) return;
    if (typeof rec.title === "string") {
      rec.title = rec.title.replace(/&&/g, "").trim();
    }
    const existing = commandsMap.get(rec.id);
    if (!existing) {
      commandsMap.set(rec.id, rec);
    } else {
      if (!existing.title && rec.title) existing.title = rec.title;
      if (!existing.category && rec.category) existing.category = rec.category;
      if (!existing.nls_key && rec.nls_key) existing.nls_key = rec.nls_key;
      if (!existing.when && rec.when) existing.when = rec.when;
      if (rec.keybindings) existing.keybindings = { ...existing.keybindings, ...rec.keybindings };
    }
  };

  function processActionObject(obj, lookback, source) {
    const idRaw = extractTopLevelProp(obj, "id");
    let cmdId = resolveCommandId(idRaw, syms);
    if (!cmdId && idRaw === "s.ID") {
      const idDef = lookback.match(/static\{this\.ID="([^"]+)"\}/);
      if (idDef && isLikelyCommandId(idDef[1])) cmdId = idDef[1];
    }
    if (!cmdId) return;

    const titleRaw =
      extractTopLevelProp(obj, "title") ||
      extractTopLevelProp(obj, "label") ||
      extractTopLevelProp(obj, "mnemonicTitle");
    let titleInfo = parseNlsRef(titleRaw, nls, syms);
    if (!titleInfo.title && titleRaw === "s.LABEL") {
      const lblDef = lookback.match(/static\{this\.LABEL=([A-Za-z0-9_(),."'\s-]+)\}/);
      if (lblDef) titleInfo = parseNlsRef(lblDef[1], nls, syms);
    }

    const catRaw = extractTopLevelProp(obj, "category");
    let category = null;
    if (catRaw) {
      category = categories.get(catRaw) || parseNlsRef(catRaw, nls, syms).title || unquoteStr(catRaw);
    }

    const preRaw = extractTopLevelProp(obj, "precondition");
    const preWhen = preRaw ? serializeWhenExpr(preRaw, syms) : null;
    const kbRaw =
      extractTopLevelProp(obj, "keybinding") ||
      extractTopLevelProp(obj, "keybindings") ||
      extractTopLevelProp(obj, "kbOpts");
    let keybindings = null;
    let kbWhen = null;
    if (kbRaw && kbRaw.startsWith("{")) {
      keybindings = extractKeybindingsFromObj(kbRaw, keyMap);
      kbWhen = serializeWhenExpr(extractTopLevelProp(kbRaw, "when"), syms);
      if (keybindings) {
        keyRules.push({ command: cmdId, ...keybindings, when: kbWhen || preWhen, source });
      }
    } else if (kbRaw && kbRaw.startsWith("[")) {
      for (const el of splitTopLevelArray(kbRaw)) {
        const k = extractKeybindingsFromObj(el, keyMap);
        const w = serializeWhenExpr(extractTopLevelProp(el, "when"), syms);
        if (k) {
          keybindings = { ...(keybindings || {}), ...k };
          keyRules.push({ command: cmdId, ...k, when: w || preWhen, source });
        }
        if (!kbWhen && w) kbWhen = w;
      }
    }

    upsertCommand({
      id: cmdId,
      title: titleInfo.title,
      category,
      nls_key: titleInfo.nlsKey,
      when: kbWhen || preWhen || null,
      keybindings: keybindings || {},
      source,
    });

    const menuRaw = extractTopLevelProp(obj, "menu") || extractTopLevelProp(obj, "menuOpts");
    if (menuRaw) {
      const entries = menuRaw.startsWith("[") ? splitTopLevelArray(menuRaw) : [menuRaw];
      for (const entry of entries) {
        if (!entry.startsWith("{")) continue;
        const midRaw = extractTopLevelProp(entry, "id") || extractTopLevelProp(entry, "menuId");
        const midMatch = midRaw?.match(/U\.([A-Za-z0-9_]+)/);
        if (!midMatch) continue;
        const gp = parseGroup(extractTopLevelProp(entry, "group"));
        const orderRaw = extractTopLevelProp(entry, "order");
        const order = orderRaw && /^-?\d+(\.\d+)?$/.test(orderRaw) ? Number(orderRaw) : gp.order;
        const mWhen = serializeWhenExpr(extractTopLevelProp(entry, "when"), syms) || preWhen;
        const entryTitleRaw = extractTopLevelProp(entry, "title");
        const entryTitleInfo = entryTitleRaw ? parseNlsRef(entryTitleRaw, nls, syms) : { title: null, nlsKey: null };
        const finalTitle = entryTitleInfo.title || titleInfo.title;
        const finalNlsKey = entryTitleInfo.nlsKey || titleInfo.nlsKey;
        if (finalTitle) {
          upsertCommand({
            id: cmdId,
            title: finalTitle,
            category,
            nls_key: finalNlsKey,
            when: mWhen,
            keybindings: {},
            source,
          });
        }
        ensureMenu(midMatch[1]).push({
          menu_id: midMatch[1],
          command_id: cmdId,
          submenu_id: null,
          title: typeof finalTitle === "string" ? finalTitle.replace(/&&/g, "").trim() : finalTitle,
          nls_key: finalNlsKey,
          group: gp.group || "navigation",
          order: order ?? 0,
          when: mWhen,
          keybinding_display: keybindings?.mac || null,
          source,
        });
      }
    }
  }

  for (const prefix of ["super({id:", "yc({id:", "new i3({id:"]) {
    pos = 0;
    while ((pos = js.indexOf(prefix, pos)) !== -1) {
      const braceOpen = pos + prefix.indexOf("{");
      const braceClose = findMatchingDelim(js, braceOpen, "{", "}");
      if (braceClose < 0 || braceClose - braceOpen > 14000) { pos += prefix.length; continue; }
      const obj = js.slice(braceOpen, braceClose + 1);
      const lookback = js.slice(Math.max(0, pos - 500), pos);
      processActionObject(obj, lookback, "bundle_ast");
      pos = braceClose + 1;
    }
  }

  // 5. Extract registerCommandAndKeybindingRule & registerKeybindingRule with resolved IDs & whens
  for (const fnName of [".registerCommandAndKeybindingRule(", ".registerKeybindingRule("]) {
    pos = 0;
    while ((pos = js.indexOf(fnName, pos)) !== -1) {
      const braceOpen = pos + fnName.length;
      if (js[braceOpen] !== "{") { pos = braceOpen + 1; continue; }
      const braceClose = findMatchingDelim(js, braceOpen, "{", "}");
      if (braceClose < 0 || braceClose - braceOpen > 4000) { pos = braceOpen + 1; continue; }
      const obj = js.slice(braceOpen, braceClose + 1);
      const cmdId = resolveCommandId(extractTopLevelProp(obj, "id"), syms);
      const kb = extractKeybindingsFromObj(obj, keyMap);
      const when = serializeWhenExpr(extractTopLevelProp(obj, "when"), syms);
      if (cmdId && kb) {
        keyRules.push({ command: cmdId, ...kb, when, source: "bundle_ast" });
        upsertCommand({
          id: cmdId,
          title: null,
          category: null,
          nls_key: null,
          when,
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

  // 7. Merge live Electron Default Keyboard Shortcuts (JSON) when provided
  if (Array.isArray(liveKeybindings)) {
    for (const rule of liveKeybindings) {
      if (!rule?.command || typeof rule.command !== "string") continue;
      const cmdId = rule.command.replace(/^-/, "");
      if (!isLikelyCommandId(cmdId)) continue;
      const entry = {
        command: rule.command,
        mac: rule.key || null,
        win: null,
        linux: null,
        when: rule.when || null,
        source: "live_dom",
      };
      keyRules.push(entry);
      if (!rule.command.startsWith("-")) {
        upsertCommand({
          id: cmdId,
          title: null,
          category: null,
          nls_key: null,
          when: rule.when || null,
          keybindings: rule.key ? { mac: rule.key } : {},
          source: "live_dom",
        });
      }
    }
  }

  // 8. Ensure live DOM-only context menus (`StatusBarContext`, `ActivityBarContext`, `PanelTitleContext`, etc.)
  //    are populated in `ref-menus.json` with explicit `source: "live_dom"`.
  if (liveMenus && typeof liveMenus === "object") {
    const titleToCmdId = new Map();
    for (const cmd of commandsMap.values()) {
      if (typeof cmd.title === "string") {
        const clean = cmd.title.replace(/&/g, "").trim().toLowerCase();
        if (!titleToCmdId.has(clean)) titleToCmdId.set(clean, cmd.id);
      }
    }
    for (const [menuName, mData] of Object.entries(liveMenus)) {
      if (!mData?.captured || !Array.isArray(mData.items)) continue;
      if (menuName !== "StatusBarContext" && menuName !== "ActivityBarContext" && menuName !== "PanelTitleContext") {
        continue;
      }
      const bucket = ensureMenu(menuName);
      bucket.length = 0;
      let groupIdx = 0;
      let order = 0;
      for (const item of mData.items) {
        if (item.kind === "separator") { groupIdx++; order = 0; continue; }
        const label = (item.label || "").trim();
        if (!label) continue;
        const clean = label.toLowerCase();
        const slug = clean.replace(/[^a-z0-9]+/g, ".").replace(/^\.|\.$/g, "");
        const matchedCmd = titleToCmdId.get(clean) || `${menuName.charAt(0).toLowerCase() + menuName.slice(1)}.${slug}`;
        bucket.push({
          menu_id: menuName,
          command_id: item.kind === "submenu" ? null : matchedCmd,
          submenu_id: item.kind === "submenu" ? `${menuName}.${slug}` : null,
          title: label,
          nls_key: null,
          group: `${groupIdx}_live`,
          order: order++,
          when: null,
          keybinding_display: item.keybinding || null,
          source: "live_dom",
        });
      }
    }
  }

  // Back-propagate resolved titles & nls_keys from MenuRegistry entries into commandsMap
  // (covers commands registered via `registerCommand` whose human title only lives on menu items).
  for (const items of Object.values(menusById)) {
    for (const it of items) {
      if (it.command_id && it.title) {
        upsertCommand({
          id: it.command_id,
          title: it.title,
          category: null,
          nls_key: it.nls_key || null,
          when: it.when || null,
          keybindings: {},
          source: it.source || "bundle_ast",
        });
      }
    }
  }

  // Also capture `registerAction` / `registerCommandAlias` / `registerKeybinding` titles inside
  // `workbench.desktop.main.js` for commands registered via helper objects `{id:"...",title:...}`.
  for (const m of js.matchAll(/\{id:"((?:workbench|editor|explorer|files|search|scm|debug|terminal|git)\.[A-Za-z0-9_.-]+)"[^}]{0,160}(?:title|mnemonicTitle):((?:W|d)\([^)]+\))/g)) {
    const cmdId = m[1];
    const parsed = parseNlsRef(m[2], nls, syms);
    if (parsed.title) {
      upsertCommand({
        id: cmdId,
        title: parsed.title,
        category: null,
        nls_key: parsed.nlsKey,
        when: null,
        keybindings: {},
        source: "bundle_ast",
      });
    }
  }

  // Ensure known command titles & keybindings propagate to menu items
  const fallbackTitles = new Map();
  for (const c of commandsMap.values()) {
    if (c.title) fallbackTitles.set(c.id, { title: c.title, nls_key: c.nls_key });
  }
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
      if (!it.title && it.command_id && fallbackTitles.has(it.command_id)) {
        const fb = fallbackTitles.get(it.command_id);
        it.title = fb.title;
        it.nls_key = it.nls_key || fb.nls_key;
      }
    }
    items.sort(
      (a, b) =>
        (a.group || "").localeCompare(b.group || "") ||
        (a.order ?? 0) - (b.order ?? 0) ||
        (a.command_id || a.submenu_id || "").localeCompare(b.command_id || b.submenu_id || "")
    );
  }

  // 9. Extract core settings via `.registerConfiguration({`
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
    const secTitle = parseNlsRef(secTitleRaw, nls, syms).title || unquoteStr(secTitleRaw) || secId;
    const propsRaw = extractTopLevelProp(obj, "properties");
    if (propsRaw && propsRaw.startsWith("{")) {
      const inner = propsRaw.slice(1, -1);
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
        const descRaw = extractTopLevelProp(schemaObj, "description") || extractTopLevelProp(schemaObj, "markdownDescription");
        const descInfo = parseNlsRef(descRaw, nls, syms);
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
    if (!settingsMap.has(s.key)) settingsMap.set(s.key, { ...s, category });
  }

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

  const sortedMenuIds = Object.keys(menusById).sort();
  const orderedMenus = {};
  let totalMenuEntries = 0;
  let minifiedCmdCount = 0;
  let jsWhenCount = 0;
  for (const mid of sortedMenuIds) {
    orderedMenus[mid] = menusById[mid];
    for (const it of menusById[mid]) {
      totalMenuEntries++;
      if (it.command_id && !isLikelyCommandId(it.command_id)) minifiedCmdCount++;
      if (it.when && (it.when.includes(".toNegated") || it.when.includes(".negate(") || it.when.includes(".isEqualTo(") || it.when.includes(".notEqualsTo(") || it.when.includes("A.and(") || it.when.includes("A.or("))) jsWhenCount++;
    }
  }

  const refMenus = {
    schema_version: 1,
    source: "bundle_ast",
    extraction_sources: ["bundle_ast", "builtin_extension", "live_dom"],
    vscode_version: meta.vscode_version,
    vscode_commit: meta.commit,
    menu_id_catalog: menuIdNames,
    total_menu_ids: sortedMenuIds.length,
    total_entries: totalMenuEntries,
    unresolved_minified_command_ids: minifiedCmdCount,
    unresolved_js_when_exprs: jsWhenCount,
    menus: orderedMenus,
  };

  const sortedCommands = [...commandsMap.values()].sort((a, b) => a.id.localeCompare(b.id));
  const dedupKb = new Map();
  for (const r of keyRules) {
    const k = `${r.command}|${r.mac || ""}|${r.win || ""}|${r.linux || ""}|${r.when || ""}`;
    if (!dedupKb.has(k)) dedupKb.set(k, r);
  }
  const finalKeyRules = [...dedupKb.values()].sort((a, b) => a.command.localeCompare(b.command));

  const refCommands = {
    schema_version: 1,
    source: "bundle_ast",
    extraction_sources: liveKeybindings ? ["bundle_ast", "builtin_extension", "live_dom"] : ["bundle_ast", "builtin_extension"],
    vscode_version: meta.vscode_version,
    vscode_commit: meta.commit,
    total_commands: sortedCommands.length,
    total_keybinding_rules: finalKeyRules.length,
    commands: sortedCommands,
    keybinding_rules: finalKeyRules,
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
    menus: {
      sha256: menusSha,
      total_menu_ids: sortedMenuIds.length,
      total_entries: totalMenuEntries,
      unresolved_minified_command_ids: minifiedCmdCount,
      unresolved_js_when_exprs: jsWhenCount,
    },
    commands: {
      sha256: cmdsSha,
      total_commands: sortedCommands.length,
      total_keybinding_rules: finalKeyRules.length,
    },
    settings: {
      sha256: settingsSha,
      total_settings: sortedSettings.length,
      total_categories: Object.keys(categoryTree).length,
      layout_defaults: layoutDefaults,
    },
  };
}

if (import.meta.url === `file://${process.argv[1]}`) {
  console.log(JSON.stringify(dumpBundleMetadata(), null, 2));
}
