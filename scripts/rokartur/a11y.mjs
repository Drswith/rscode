// macOS port/tools/ui/a11y-check. Inputs go only to the two private child windows.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { DEFAULT_VSCODE_BIN, REPO_ROOT, VSCODE_APP_RESOURCES } from '../ref-dump/common.mjs';
import { revision } from './cases.mjs';
import { environment, setup } from './fixture.mjs';

const out = join(REPO_ROOT, 'target/rokartur/a11y');
const swift = fileURLToPath(new URL('./a11y.swift', import.meta.url));
const save = (name, value) => writeFileSync(join(out, name + '.json'), JSON.stringify(value, null, 2) + '\n');

export function checkAX(tree, editor, help, reference = false) {
  return {
    outline: tree.includes('AXOutline "Files Explorer"') || tree.includes('AXOutline (Files Explorer)'),
    row: tree.includes('AXRow "notes.txt"') || tree.includes('AXRow (notes.txt)'),
    textArea: reference ? tree.includes('AXTextArea') : tree.includes('AXTextArea "Editor content"'),
    editorLine: editor.line === 2 && !!editor.value?.split('\n')[2]?.startsWith('This file opens in the editor for the pixel check.'),
    help: !!help.value?.includes('You are in a code editor.'),
  };
}

export function workbenchWindows(windows, pid) {
  return windows.filter(w => w.pid === pid && w.layer === 0 && w.bounds.width >= 500)
    .map(w => w.window_id).sort((a, b) => a - b);
}

export function verdict({vs, rs}) {
  if (vs.error || !Object.values(vs.checks).every(Boolean)) return 'reference-incomplete';
  if (rs.error) return 'replay-error';
  return Object.values(rs.checks).every(Boolean) ? 'passed' : 'different';
}

function json(cmd, args) {
  return JSON.parse(execFileSync(cmd, args, {encoding: 'utf8', timeout: 25000, killSignal: 'SIGKILL', maxBuffer: 4e6}));
}

async function capture(side, root) {
  const vs = side === 'vs';
  const ws = setup(root, {settings: {'editor.accessibilitySupport': 'auto'}}, side);
  const exe = vs ? DEFAULT_VSCODE_BIN : resolve(REPO_ROOT, 'target/debug/rscode');
  const args = ['--new-window', '--user-data-dir', join(root, 'profile'), '--extensions-dir', join(root, 'extensions')];
  if (vs) args.push('--disable-workspace-trust', '--disable-background-networking', '--proxy-server=127.0.0.1:1',
    '--disable-updates', '--skip-release-notes', '--skip-welcome', '--use-mock-keychain', '--locale=en-US');
  const child = spawn(exe, [...args, ws, join(ws, 'notes.txt')], {
    env: environment(root), cwd: ws, stdio: 'ignore', timeout: 120000, killSignal: 'SIGKILL',
  });
  await once(child, 'spawn');
  const {pid} = child;
  const closed = once(child, 'close');
  const stop = () => child.kill('SIGKILL');
  process.once('exit', stop);
  const assertAlive = () => assert.ok(child.exitCode === null && child.signalCode === null, side + ' exited early');
  const cua = (op, args) => {
    assertAlive();
    return json('cua-driver', ['call', op, JSON.stringify({session: 'rscode-ax-' + pid, pid, ...args})]);
  };
  try {
    await sleep(vs ? 12000 : 6000);
    const windowIDs = () => workbenchWindows(cua('list_windows', {}).windows, pid);
    const [window_id] = windowIDs();
    assert.ok(window_id, side + ' has no main window');
    const keys = (...keys) => cua(keys.length === 1 ? 'press_key' : 'hotkey', {
      window_id, delivery_mode: 'background', ...(keys.length === 1 ? {key: keys[0]} : {keys}),
    });
    const dump = async name => {
      // Chromium may expose its WindowServer surface before AXWindows is available.
      for (let attempt = 0; attempt < 4; attempt++) {
        const state = cua('get_window_state', {window_id, include_screenshot: false, max_elements: 2000, timeout_ms: 5000});
        save(side + '-' + name, state);
        if (!state.truncated && !state.degraded_reason && state.tree_markdown) return state.tree_markdown;
        await sleep(1000);
      }
      throw Error(side + ' incomplete AX tree at ' + name);
    };
    const area = label => {
      assertAlive();
      return json('swift', [swift, String(pid), label]);
    };
    await dump('open');
    // A startup accessibility prompt may own focus even after the file is visible.
    keys('cmd', '1');
    await sleep(500);
    keys('down');
    keys('down');
    await sleep(500);
    const moved = await dump('down-twice');
    const editor = area('');
    keys('cmd', 'shift', 'e');
    await sleep(500);
    const tree = await dump('explorer');
    keys('option', 'f1');
    await sleep(500);
    await dump('accessibility-help');
    const help = area('Accessibility Help');
    keys('escape');
    save(side + '-text', {editor, help});
    // ui-pair/new-window: count OS surfaces independently of the cpui outbox.
    await sleep(400);
    const before = windowIDs();
    assert.deepEqual(before, [window_id], 'unexpected initial window set');
    keys('cmd', 'shift', 'n');
    await sleep(4000);
    const after = windowIDs();
    save(side + '-new-window', {before, after});
    return {pid, window_id, line: editor.line ?? null, statusBar: moved.match(/Ln \d+, Col \d+/)?.[0] ?? null,
      windows: [before.length, after.length],
      checks: {...checkAX(tree, editor, help, vs), newWindow: after.includes(window_id) && after.length === 2}};
  } finally {
    stop();
    await closed;
    process.removeListener('exit', stop);
  }
}

async function main() {
  assert.equal(process.platform, 'darwin');
  const version = JSON.parse(readFileSync(join(VSCODE_APP_RESOURCES, 'package.json'))).version;
  assert.equal(version, '1.151.1');
  mkdirSync(out, {recursive: true});
  const summary = {source: 'port/tools/ui/a11y-check', revision, version, delivery: 'background', isolatedKeychain: true};
  for (const side of ['vs', 'rs']) {
    for (const name of ['open', 'down-twice', 'explorer', 'accessibility-help', 'text', 'new-window']) {
      rmSync(join(out, side + '-' + name + '.json'), {force: true});
    }
    const root = mkdtempSync(join(tmpdir(), 'rscode-a11y-'));
    try {
      summary[side] = await capture(side, root);
    } catch (err) {
      summary[side] = {error: err.message.slice(0, 500)};
    } finally {
      rmSync(root, {recursive: true, force: true, maxRetries: 5});
    }
  }
  summary.status = verdict(summary);
  summary.passed = summary.status === 'passed';
  save('summary', summary);
  console.log(JSON.stringify(summary, null, 2));
  if (!summary.passed) process.exitCode = 1;
}

if (import.meta.main) {
  for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.once(signal, () => process.exit(1));
  await main();
}
