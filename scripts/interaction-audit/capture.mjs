import { closeReference } from './close.mjs';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';
import {
  DEFAULT_VSCODE_BIN,
  loadPlaywright,
  createFixtureWorkspace,
  readVscodeMetadata,
  writeJson,
  VIEWPORT_W,
  VIEWPORT_H,
} from '../ref-dump/common.mjs';
import { controlScenes, recordPanel } from './panel.mjs';
import { listSize, recordStates } from './states.mjs';
import { recordMenu } from './menu.mjs';
import { recordOverlays } from './overlays.mjs';
import { inspector } from './dom.mjs';
import { environment } from '../rokartur/fixture.mjs';
import { scenes, listScenes, probes, leftPolicy, navigation, navigationPath, navigationPoints } from './scenes.mjs';

const pointOutside = [704, 730];
export function fixture(root, delay, theme, scene) {
  const ws = path.join(root, 'workspace');
  createFixtureWorkspace(ws);
  if (scene === 'stateScroll')
    fs.appendFileSync(
      path.join(ws, 'src/app.ts'),
      Array.from({ length: 160 }, (_, i) => `// audit line ${i + 1}\n`).join(''),
    );
  fs.unlinkSync(path.join(ws, '.vscode/tasks.json'));
  const git = (...args) =>
    execFileSync(
      'git',
      [
        '-c',
        'core.hooksPath=/dev/null',
        '-c',
        'commit.gpgsign=false',
        '-c',
        'user.name=Fixture',
        '-c',
        'user.email=fixture@example.invalid',
        ...args,
      ],
      { cwd: ws, env: environment(root) },
    );
  const rows = Object.hasOwn(listScenes, scene)
    ? Array.from({ length: listSize }, (_, i) => path.join(ws, 'probe-row-' + String(i).padStart(3, '0') + '.txt')) : [];
  for (const name of rows) fs.writeFileSync(name, 'ROWMARK\n', { flag: 'wx' });
  git('init', '-q', '-b', 'main');
  git('add', '.');
  git('commit', '-qm', 'initial');
  if (scene === 'stateChangesRows')
    for (const name of rows) fs.appendFileSync(name, 'changed\n');
  fs.appendFileSync(path.join(ws, 'src/lib.rs'), '\n// modified\n');
  const settings = path.join(root, 'profile/User/settings.json');
  writeJson(settings, {
    'window.titleBarStyle': 'custom',
    'window.menuStyle': 'custom',
    'window.commandCenter': true,
    'window.menuBarVisibility': 'toggle',
    'workbench.colorTheme': theme,
    'workbench.experimental.modernUI': theme !== 'Default Dark Modern',
    'workbench.startupEditor': 'none',
    'workbench.secondarySideBar.defaultVisibility': 'hidden',
    'workbench.hover.delay': delay,
    'editor.accessibilitySupport': 'off',
    'editor.minimap.enabled': false,
    'editor.fontSize': 13,
    'editor.cursorBlinking': 'solid',
    'editor.hover.delay': delay,
    'editor.occurrencesHighlight': 'off',
    'breadcrumbs.enabled': true,
    'chat.disableAIFeatures': true,
    'update.mode': 'none',
    'telemetry.telemetryLevel': 'off',
    'extensions.autoUpdate': false,
    'extensions.autoCheckUpdates': false,
    'extensions.ignoreRecommendations': true,
    'workbench.enableExperiments': false,
    'workbench.tips.enabled': false,
    'terminal.integrated.tabs.enabled': true,
    'terminal.integrated.tabs.showActiveTerminal': 'always',
    'terminal.integrated.shellIntegration.enabled': false,
    'terminal.integrated.gpuAcceleration': 'off',
  });
  return { ws, settings };
}

function mismatchedLayout(base, state) {
  return (
    base.side !== state.side ||
    base.tab !== state.tab ||
    base.auxiliary !== state.auxiliary ||
    base.find !== state.find ||
    base.tabs.join() !== state.tabs.join()
  );
}

async function record(page, dir, plan, config, app, ws) {
  const api = await page.evaluateHandle(inspector);
  const inspect = (point) => api.evaluate((a, [p, scene]) => a.state(p, scene), [point, plan.scene]);
  if (plan.scene.startsWith('stateBlur')) {
    const session = await page.context().newCDPSession(page);
    await session.send('Emulation.setFocusEmulationEnabled', { enabled: false });
    await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].focus());
  }
  const scan = (scope) => api.evaluate((a, s) => a.inventory(s), scope);
  const [scope, ...entry] = scenes[plan.scene];
  const { events } = plan;
  let cursor = pointOutside;
  async function step(op, wait, point = cursor, key = '', phase = '', target = null, save = false) {
    const [x, y] = point;
    const wheel =
      op === 'scroll' &&
      (await page.evaluateHandle(() => {
        const data = {};
        document.addEventListener(
          'wheel',
          (event) => {
            const { wheelDeltaY, deltaY, deltaMode } = event;
            const overList = event.composedPath().some(e => e.classList?.contains('monaco-list'));
            Object.assign(data, { wheelDeltaY, deltaY, deltaMode, overList });
          },
          { capture: true, passive: true, once: true },
        );
        return data;
      }));
    if (op === 'key') await page.keyboard.press(key);
    else if (op === 'text') await page.keyboard.insertText(key);
    else if (op === 'blur' || op === 'focus') {
      await app.evaluate(({ BrowserWindow }, method) => BrowserWindow.getAllWindows()[0][method](), op);
      await page.waitForFunction((focused) => document.hasFocus() === focused, op === 'focus', {
        timeout: 3500,
      });
    } else if (op === 'create' || op === 'remove') {
      const file = path.join(ws, 'audit-added.txt');
      if (op === 'create') fs.writeFileSync(file, 'audit\n', { flag: 'wx' });
      else fs.unlinkSync(file);
      await page
        .locator('.part.sidebar .monaco-list-row')
        .filter({ hasText: 'audit-added.txt' })
        .first()
        .waitFor({ state: op === 'create' ? 'visible' : 'hidden', timeout: 5000 });
    } else {
      if (x !== cursor[0] || y !== cursor[1] || op === 'move') await page.mouse.move(x, y);
      if (op === 'scroll') await page.mouse.wheel(0, Number(key));
      if (op === 'down') await page.mouse.down();
      if (op === 'up') await page.mouse.up();
      if (op === 'right' || op === 'click') {
        // Holding the right button can dispatch mouseup to a new panel menu item.
        const delay = op === 'right' && target?.zone === 'panel' ? 0 : 25;
        await page.mouse.click(x, y, { button: op === 'right' ? 'right' : 'left', delay });
      }
      cursor = point;
    }
    if (wait) await page.waitForTimeout(wait);
    const event = { op, point, key, wait, phase, owner: target?.owner, seq: events.length };
    if (wheel) {
      event.wheel = await wheel.jsonValue();
      await wheel.dispose();
      assert(Number.isFinite(event.wheel.deltaY), 'wheel event was not delivered');
    }
    if (phase) {
      event.state = await inspect(point);
      if (plan.scene === 'stateWindow') event.state.panelSwitch = event.state.tab;
      if (save) {
        event.image = 'vs-' + event.seq + '.png';
        await page.screenshot({ path: path.join(dir, event.image), scale: 'css', timeout: 10000 });
      }
    }
    events.push(event);
    return event.state;
  }
  await step('move', 40);
  for (const route of entry) {
    if (typeof route === 'string')
      await step('key', route === 'Meta+k' ? 80 : 460, cursor, route, 'entry', null, true);
    else if (route.text) await step('text', 520, cursor, route.text, 'entry', null, true);
    else {
      let elements = page.locator(route.selector).filter({ visible: true });
      if (route.name) elements = elements.filter({ hasText: route.name });
      const b = await elements.first().boundingBox({ timeout: 3500 });
      assert(b, 'missing route ' + route.selector);
      const pt = [Math.floor(b.x + b.width / 2), Math.floor(b.y + b.height / 2)];
      await step('move', 90, pt);
      await step(route.button || 'click', 540, pt, '', 'entry', null, true);
      if (plan.scene === 'profiles') {
        // The first click can leave either app with its menu closed. Record it,
        // then reset both before opening the menu with the same input.
        await step('key', 280, pt, 'Escape', 'reset', null, true);
        await step('move', 140, pointOutside);
        await step('move', 90, pt);
        await step('click', 540, pt, '', 'entry', null, true);
      }
    }
  }
  if (scope !== '.monaco-menu') await step('move', 120, pointOutside);
  const base = await step('wait', 330, cursor, '', 'base', null, true);
  const inventory = await scan(scope);
  plan.inventory = inventory;
  const { targets } = inventory;
  assert(targets.length, 'no visible targets for ' + scope);
  const traversal = plan.scene === 'stateWindow' ? 'panelSwitch' : plan.scene;
  if (traversal.startsWith('state')) return recordStates({ page, plan, scope, step, scan, base });
  if (['cancelPress', 'resize'].includes(plan.scene)) {
    const resize = plan.scene === 'resize';
    const controls = targets.filter(
      (t) => resize || /^Toggle (Primary Side Bar|Secondary Side Bar|Panel)/i.test(t.name),
    );
    assert(controls.length, 'no draggable control');
    for (const t of controls) {
      const [x, y] = t.point;
      const end = resize ? [x + 60, y] : [x, y + t.rect[3] + 8];
      await step('move', 320, t.point, '', 'dwell', t, true);
      await step('down', 80, t.point, '', 'press', t, true);
      await step('move', 170, end, '', 'drag', t, true);
      await step('up', 220, end, '', 'release', t, true);
    }
    plan.distinctPoints = controls.length * 2;
    return;
  }
  // These traversals exercise the live tab order (including newly contributed
  // tabs), and keep the intermediate target inventories for coverage accounting.
  if (navigation.includes(traversal)) {
    const paths = navigationPath(traversal, targets);
    const probe = plan.scene !== 'stateWindow' && !config.limit;
    assert(paths.length, 'empty navigation path');
    plan.distinctPoints = probe ? new Set(paths.flatMap(({t,p}) =>
      navigationPoints(traversal,t,p).map((pt) => pt.join()))).size : paths.length;
    plan.reached = [];
    for (const { t, p } of paths) {
      if (probe) await step('move', 220, pointOutside);
      const target = await inspect(p);
      if (/trash|kill|discard|commit|delete|install|close/.test(target.hit)) continue;
      if (probe) {
        const matches = (point) => api.evaluate((a, v) => a.matches(v), { ...t, point });
        for (const point of navigationPoints(traversal, t, p)) {
          await step('move', 70, point, '', point === p ? 'center' : 'child', t);
          assert(await matches(point), 'stale navigation hit ' + point);
          await step('wait', config.delay + 130, point, '', 'dwell', t, true);
          if (t.name === 'Ports') continue;
          const menu = await step('right', 160, point, '', 'context', t, true);
          if (menu.menus.length) await step('key', 250, point, 'Escape');
          await step('move', 180, pointOutside);
        }
        await step('move', 75, p);
        assert(await matches(p), 'moved before press ' + p);
        await step('wait', 0, p, '', 'ready', t, true);
      } else await step('move', 75, p, '', 'center', t);
      await step('down', 68, p, '', 'press', t, true);
      const state = await step('up', 465, p, '', 'release', t, true);
      if (plan.scene === 'stateWindow') {
        assert(state.panel && state.panel[3] > 0, 'panel not visible');
        assert.equal(state.panelSwitch, t.name);
      }
      const next = await scan(plan.scene === 'activitySwitch' ? '.part.sidebar' : scope);
      plan.reached.push({ seq: events.length - 1, targets: next.targets });
      if (state.menus.length) await step('key', 220, p, 'Escape');
    }
    return;
  }
  const menuScene = scope === '.monaco-menu';
  // Some title/row actions are display:none until the parent is hovered.
  const transient = new Set();
  const visited = new Set();
  for (const t of targets.slice()) {
    if (!/monaco-list-row|pane-header|^tab\.|composite.title/.test(t.kind)) continue;
    await step('move', 36, t.point);
    const additions = await scan(
      '.monaco-list-row:hover, .pane-header:hover, .tab:hover, .composite.title:hover',
    );
    for (const child of additions.targets) {
      const signature = child.kind + child.rect.join();
      if (
        visited.has(signature) ||
        targets.some((v) => v.kind === child.kind && v.rect.join() === child.rect.join())
      )
        continue;
      visited.add(signature);
      child.owner = 100000 + targets.length;
      child.reveal = t.point;
      transient.add(child.owner);
      targets.push(child);
    }
  }
  await step('move', 100, pointOutside);
  const points = probes(targets, config);
  plan.distinctPoints = points.length;
  const owners = new Map(targets.map((t) => [t.owner, t]));
  const selected = config.limit ? points.slice(0, config.limit) : points;
  const enter = async (t) => {
    if (transient.has(t.owner)) await step('move', 50, t.reveal);
  };
  for (const { point, type, owner } of selected) {
    const t = owners.get(owner);
    await enter(t);
    await step('move', type === 'edge' ? 0 : 30, point, '', type, t, false);
    if (config.dense || type === 'center' || type === 'seam')
      await step('wait', config.delay + 130, point, '', 'dwell', t, true);
  }
  await step('move', 240, pointOutside, '', 'leave', null, true);
  const more = async () => {
    const options = { plan, scope, step, api, enter, base, targets, scan };
    await recordMenu(options);
    await recordOverlays(options);
    await recordPanel(options);
    if (events.some((e) => e.phase === 'ready'))
      plan.distinctPoints = new Set(events.filter((e) => e.owner != null).map((e) => e.point.join())).size;
  };
  // A click that dismisses an existing overlay is not a context-menu probe.
  if (menuScene) {
    if (!config.limit) await more();
    await step('key', 180, cursor, 'Escape', 'escape', null, true);
    return;
  }
  if (!base.quick && !base.modal.length && !base.notifications)
    for (const { point, type, owner } of selected) {
      const t = owners.get(owner);
      // Native terminal right-click may paste the host clipboard.
      if (type === 'edge' || /xterm|terminal-wrapper|terminal-groups-container/.test(t.kind)) continue;
      await enter(t);
      await step('move', 40, point);
      const before = await inspect(point);
      assert(!mismatchedLayout(base, before), 'view changed before right click ' + point);
      if (/xterm|terminal-widget|terminal-wrapper/.test(before.hit)) continue;
      const state = await step('right', 105, point, '', 'context', t, true);
      assert(!mismatchedLayout(base, state), 'view changed during right click ' + point);
      let open = state.menus.length;
      for (let i = 0; i < 3 && open; i++) {
        await step('key', 145, cursor, 'Escape');
        open = (await inspect(point)).menus.length;
      }
      if ((await inspect(point)).menus.length) {
        plan.stop = 'menu did not close';
        return;
      }
    }
  for (const { point, type, owner } of selected) {
    const t = owners.get(owner);
    const policy = leftPolicy(t);
    if (type !== 'center' || !policy) continue;
    await enter(t);
    await step('move', 55, point);
    const before = await inspect(point);
    if (
      !before.hit.includes('codicon') &&
      !before.hit.includes('toggle') &&
      !t.kind.includes('statusbar-item')
    )
      continue;
    const check = policy === 'toggle' && controlScenes.includes(plan.scene);
    if (check) await step('wait', 0, point, '', 'ready', t, true);
    await step('down', 65, point, '', 'press', t, true);
    const persist = plan.scene === 'settings' && policy === 'toggle';
    const state = await step('up', persist ? 1100 : 230, point, '', 'release', t, true);
    if (policy === 'toggle') {
      const restored = await step('click', persist ? 1100 : 130, point, '', 'restore', t, true);
      if (persist || check) {
        assert(before.selected && state.selected !== before.selected, 'checkbox did not change');
        assert.equal(restored.selected, before.selected, 'checkbox failed to restore');
      }
    } else if (
      state.menus.length ||
      state.quick ||
      state.notifications ||
      state.modal.length > base.modal.length
    )
      await step('key', 160, cursor, 'Escape');
    else {
      (plan.unclassified ??= []).push(events.length - 1);
      if (mismatchedLayout(base, state)) {
        plan.stop = 'unexpected view after left click';
        break;
      }
      await step('key', 140, cursor, 'Escape');
    }
  }
  if (!config.limit) await more();
}
export async function capture(scene, out, config) {
  const dir = path.join(out, scene);
  fs.mkdirSync(dir, { recursive: true });
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'rscode-interaction-'));
  const plan = { scene, meta: readVscodeMetadata(), config, events: [] };
  let app;
  try {
    const { ws } = fixture(tmp, config.delay, config.theme, scene);
    app = await loadPlaywright()._electron.launch({
      executablePath: DEFAULT_VSCODE_BIN,
      timeout: 30000,
      args: [
        '--new-window',
        '--use-mock-keychain',
        '--user-data-dir=' + path.join(tmp, 'profile'),
        '--extensions-dir=' + path.join(tmp, 'extensions'),
        '--locale=en-US',
        '--force-color-profile=srgb',
        '--force-device-scale-factor=1',
        '--proxy-server=127.0.0.1:1',
        '--disable-background-networking',
        '--disable-backgrounding-occluded-windows',
        '--disable-renderer-backgrounding',
        '--disable-background-timer-throttling',
        '--disable-workspace-trust',
        '--skip-welcome',
        '--skip-release-notes',
        ws,
        path.join(ws, 'src/app.ts'),
      ],
      env: environment(tmp),
    });
    const page = await app.firstWindow({ timeout: 30000 });
    await page.waitForSelector('.part.titlebar');
    plan.initialSize = await page.evaluate(() => [innerWidth, innerHeight]);
    const size = [VIEWPORT_W, VIEWPORT_H];
    await app.evaluate(({ BrowserWindow }, [w, h]) => {
      const win = BrowserWindow.getAllWindows()[0];
      win.setContentSize(w, h);
    }, size);
    await page.waitForTimeout(2400);
    assert.deepEqual(await page.evaluate(() => [innerWidth, innerHeight]), size);
    assert.equal(await app.evaluate(({ app }) => app.getVersion()), '1.151.1');
    await record(page, dir, plan, config, app, ws);
  } catch (e) {
    plan.error = e.message;
  } finally {
    if (app) await closeReference(app);
    fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 3 });
    writeJson(path.join(dir, 'baseline.json'), plan);
  }
  console.log(
    scene,
    plan.inventory?.targets.length,
    'targets',
    plan.events.length,
    'events',
    plan.error || plan.stop || '',
  );
  return plan;
}
