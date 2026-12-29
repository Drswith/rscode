// Adapted from rokartur/rscode edb1012d, port/tools/reference/ref-menubar and ref-commands.
// Copyright (c) 2026 - present Artur Rok (Apache-2.0). Use isolated packaged VS Code and RSCode.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import {
  DEFAULT_VSCODE_BIN,
  REPO_ROOT,
  loadPlaywright,
  readVscodeMetadata,
  writeJson,
} from '../ref-dump/common.mjs';
import { environment, setup, write } from './fixture.mjs';
import { buildNlsTable } from '../ref-dump/dump-bundle-metadata.mjs';

export const out = path.join(REPO_ROOT, 'target/rokartur/registry');
const runner = fileURLToPath(new URL('./registry.swift', import.meta.url));

// VS Code's message is a length-prefixed VSBuffer with trailing IPC fields.
export function firstJson(text) {
  let depth = 0,
    quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted && c === '\\') i++;
    else if (c === '"') quoted = !quoted;
    else if (!quoted && c === '{') depth++;
    else if (!quoted && c === '}' && --depth === 0) return JSON.parse(text.slice(0, i + 1));
  }
  throw Error('unterminated menubar JSON');
}

// This local, read-only probe runs exclusively inside the reference's disposable extension host.
async function activate() {
  const commands = require('vscode').commands;
  const fs = require('node:fs');
  const path = require('node:path');
  const dest = path.join(__dirname, 'commands.json');
  try {
    // Sample after built-ins finish registering. Keep the samples so a changing set is visible.
    const samples = [];
    const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
    await delay(3500);
    let latest;
    let stable = false;
    for (let i = 0; i < 5; i++) {
      const [ids, actions, contextKeys] = await Promise.all([
        commands.getCommands(false),
        commands.executeCommand('_getAllCommands', false),
        commands.executeCommand('getContextKeyInfo'),
      ]);
      samples.push({ registered: ids.length, actions: actions.length, contextKeys: contextKeys.length });
      const snapshot = { ids: ids.sort(), actions, contextKeys };
      stable = latest !== undefined && JSON.stringify(latest) === JSON.stringify(snapshot);
      latest = snapshot;
      if (stable) break;
      await delay(1000);
    }
    fs.writeFileSync(dest + '.tmp', JSON.stringify({ ...latest, samples, stable }));
  } catch (error) {
    fs.writeFileSync(dest + '.tmp', JSON.stringify({ error: String(error) }));
  }
  fs.renameSync(dest + '.tmp', dest);
}

// Equivalent to ref-nls-clone on the packaged renderer: its NLS indices map directly to
// out/nls.keys.json. Only the last, dedicated probe reload is tagged. No app files change.
async function collectTags(win, messages, probeFile) {
  await win.addInitScript(() => {
    Object.defineProperty(globalThis, '_VSCODE_NLS_MESSAGES', {
      configurable: true,
      set(messages) {
        const tagged = messages.map((text, i) =>
          typeof text === 'string'
            ? text + '\uE000' + String.fromCharCode(0xe001 + (i >> 12), 0xe001 + (i & 4095))
            : text,
        );
        Object.defineProperty(globalThis, '_VSCODE_NLS_MESSAGES', {
          value: tagged,
          configurable: true,
          writable: true,
        });
      },
    });
  });
  fs.rmSync(probeFile, { force: true });
  await messages.evaluate((s) => {
    delete s.latest;
    s.updates = 0;
  });
  await win.reload();
  await win.waitForSelector('.part.statusbar');
  await sleep(5000);
  for (let i = 0; i < 35 && !fs.existsSync(probeFile); i++) await sleep(500);
  const { latest } = await messages.jsonValue();
  const { actions, error } = fs.existsSync(probeFile)
    ? JSON.parse(fs.readFileSync(probeFile))
    : { error: 'missing tagged probe' };
  const length = await win.evaluate(() => globalThis._VSCODE_NLS_MESSAGES?.length);
  return { length, actions, error, menubar: latest ? firstJson(latest) : null };
}

async function reference(root, ws) {
  const probe = 'extensions/rscode.registry-probe-1.0.0/';
  write(
    root,
    probe + 'package.json',
    JSON.stringify({
      name: 'registry-probe',
      publisher: 'rscode',
      version: '1.0.0',
      engines: { vscode: '^1.151.0' },
      activationEvents: ['onStartupFinished'],
      main: './extension.js',
    }),
  );
  write(root, probe + 'extension.js', 'exports.activate = ' + activate.toString());
  const app = await loadPlaywright()._electron.launch({
    executablePath: DEFAULT_VSCODE_BIN,
    cwd: ws,
    env: environment(root),
    timeout: 60000,
    args: [
      '--new-window',
      '--user-data-dir=' + root + '/profile',
      '--extensions-dir=' + root + '/extensions',
      '--locale=en-US',
      '--use-mock-keychain',
      '--disable-updates',
      '--skip-welcome',
      '--skip-release-notes',
      '--disable-workspace-trust',
      '--proxy-server=127.0.0.1:1',
      '--disable-background-networking',
      '--disable-backgrounding-occluded-windows',
      '--disable-renderer-backgrounding',
      '--disable-background-timer-throttling',
      ws,
      path.join(ws, 'notes.txt'),
    ],
  });
  try {
    const win = await app.firstWindow({ timeout: 45000 });
    await win.waitForSelector('.part.statusbar');
    const version = await app.evaluate(({ app }) => app.getVersion());
    assert.equal(version, '1.151.1');
    const metadata = readVscodeMetadata();
    assert.equal(metadata.vscode_version, version);
    const probeFile = path.join(root, probe, 'commands.json');
    const messages = await app.evaluateHandle(({ ipcMain }) => {
      const state = { updates: 0 };
      ipcMain.on('vscode:message', (_event, buffer) => {
        if (!ArrayBuffer.isView(buffer)) return;
        const text = Buffer.from(buffer.buffer, buffer.byteOffset, buffer.byteLength).toString('utf8');
        const index = text.indexOf('{"menus":');
        if (
          index >= 0 &&
          text.includes('"File":{"items":', index) &&
          text.includes('"keybindings":{', index)
        ) {
          state.latest = text.slice(index);
          state.updates++;
        }
      });
      return state;
    });
    await win.reload();
    await win.waitForSelector('.part.statusbar');
    await sleep(5000);
    for (let i = 0; i < 35; i++) {
      if (fs.existsSync(probeFile) && (await messages.evaluate((s) => s.updates > 0))) break;
      await sleep(500);
    }
    const { latest, updates } = await messages.jsonValue();
    const native = await app.evaluate(({ Menu }) => {
      const dump = (menu) =>
        menu.items.map((item) => ({
          label: item.label,
          type: item.type,
          role: item.role,
          accelerator: item.accelerator,
          enabled: item.enabled,
          visible: item.visible,
          checked: item.checked,
          submenu: item.submenu ? dump(item.submenu) : undefined,
        }));
      return dump(Menu.getApplicationMenu());
    });
    const commands = fs.existsSync(probeFile)
      ? JSON.parse(fs.readFileSync(probeFile))
      : { error: 'VS Code extension host did not return commands' };
    const frontmost = await win.evaluate(() => document.hasFocus());
    const ax = readAX(app.process().pid);
    let tagged;
    try {
      tagged = await collectTags(win, messages, probeFile);
    } catch (error) {
      tagged = { error: String(error) };
    }
    return {
      version,
      commit: metadata.commit,
      updates,
      native,
      ax,
      frontmost,
      menubar: latest ? firstJson(latest) : null,
      commands,
      tagged,
    };
  } finally {
    const child = app.process();
    const timer = setTimeout(() => child.kill('SIGKILL'), 5000);
    try {
      await app.close();
    } finally {
      clearTimeout(timer);
    }
  }
}

function readAX(pid) {
  if (process.platform !== 'darwin') return { unavailable: 'macOS AX required' };
  try {
    const raw = execFileSync('xcrun', ['swift', runner, String(pid)], {
      encoding: 'utf8',
      timeout: 30000,
      maxBuffer: 8e6,
    });
    return JSON.parse(raw);
  } catch (error) {
    return {
      unavailable:
        error.status === 2
          ? 'macOS AX access unavailable'
          : 'AX reader failed (' + (error.status ?? error.code) + ')',
    };
  }
}

async function nativeMenu(exe, root, ws) {
  if (process.platform !== 'darwin') return { unavailable: 'macOS AX required' };
  const child = spawn(
    exe,
    [
      '--new-window',
      '--user-data-dir',
      root + '/profile',
      '--extensions-dir',
      root + '/extensions',
      ws,
      path.join(ws, 'notes.txt'),
    ],
    {
      cwd: ws,
      env: { ...environment(root), SHELL: '/usr/bin/false' },
      stdio: 'ignore',
      timeout: 60000,
      killSignal: 'SIGKILL',
    },
  );
  await once(child, 'spawn');
  const closed = once(child, 'close');
  try {
    await sleep(4000);
    if (child.exitCode !== null || child.signalCode)
      return { unavailable: 'RSCode exited before inspection' };
    return readAX(child.pid);
  } finally {
    child.kill('SIGKILL');
    await closed;
  }
}

function build(args, name) {
  const lines = execFileSync(
    'cargo',
    ['build', '--locked', ...args, '--message-format=json-render-diagnostics'],
    { encoding: 'utf8', cwd: REPO_ROOT, maxBuffer: 18e6 },
  );
  const result = lines
    .trim()
    .split('\n')
    .map(JSON.parse)
    .find((d) => d.target?.name === name && d.executable);
  assert(result, 'missing ' + name);
  return result.executable;
}

export async function captureRegistry() {
  const app = build(['-p', 'rscode', '--bin', 'rscode'], 'rscode');
  const example = build(['-p', 'rscode-workbench', '--example', 'rokartur_registry'], 'rokartur_registry');
  for (const side of ['rs', 'vs']) {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'rscode-registry-'));
    try {
      const ws = setup(root, { settings: { 'window.menuStyle': 'native' } }, side);
      if (side === 'rs') {
        const model = JSON.parse(
          execFileSync(example, [root], {
            cwd: ws,
            env: environment(root),
            encoding: 'utf8',
            maxBuffer: 8e6,
          }),
        );
        model.native = await nativeMenu(app, root, ws);
        const src = path.join(REPO_ROOT, 'crates/rscode-workbench/src');
        model.descriptors = descriptors(fs.readFileSync(path.join(src, 'nls/keys.rs'), 'utf8'));
        const labels = fs.readFileSync(
          path.join(src, 'keybindings_editor/vscode_command_labels.txt'),
          'utf8',
        );
        model.shortcutLabels = Object.fromEntries(
          labels
            .split(/\r?\n/)
            .filter((l) => l && !l.startsWith('#'))
            .map((l) => {
              const split = l.indexOf('\t');
              assert(split > 0, 'invalid shortcut label');
              return [l.slice(0, split), l.slice(split + 1)];
            }),
        );
        writeJson(path.join(out, 'rs.json'), model);
      } else {
        writeJson(path.join(out, 'vs.json'), await reference(root, ws));
        writeJson(path.join(out, 'nls.json'), buildNlsTable());
      }
    } finally {
      fs.rmSync(root, { recursive: true, force: true, maxRetries: 4 });
    }
  }
}

// Fail closed if the set of declarations no longer fits the three-string format.
export function descriptors(source) {
  const declarations = source.match(/pub\s+const\s+\w+\s*:\s*NlsKey\b/g) || [];
  const keys = [];
  for (const [, name, args] of source.matchAll(
    /pub\s+const\s+(\w+)\s*:\s*NlsKey\s*=\s*NlsKey::new\(([\s\S]*?)\);/g,
  )) {
    const values = JSON.parse('[' + args.replace(/,\s*$/, '') + ']');
    assert(values.length === 3 && values.every((v) => typeof v === 'string'));
    const [module, key, text] = values;
    keys.push({ name, module, key, text });
  }
  assert(keys.length > 0 && keys.length === declarations.length, 'NLS declaration shape changed');
  return keys;
}
