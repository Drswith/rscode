import { publisherReference } from './publisher.mjs';
import { closeReference } from '../interaction-audit/close.mjs';
import { DEFAULT_VSCODE_BIN, loadPlaywright, writeJson } from '../ref-dump/common.mjs';
import { inspector } from '../interaction-audit/dom.mjs';
import { resolveTarget } from './probes.mjs';
import { setup, environment } from './fixture.mjs';
import path from 'node:path';
import fs from 'node:fs';
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

// The upstream ref-hover samples the displayed bubble every 25 ms. A moving pointer
// starts a fresh measurement; a warm hover is deliberately not dismissed here.
function monitor() {
  const box = (e) => {
    const b = e.getBoundingClientRect();
    return [b.x, b.y, b.width, b.height];
  };
  const node = (e) => {
    if (!e) return null;
    const style = getComputedStyle(e);
    return {
      role: e.getAttribute('role'),
      name: e.getAttribute('aria-label'),
      cls: String(e.className),
      text: (e.innerText || '').trim().slice(0, 300),
      box: box(e),
      style: Object.fromEntries(
        [
          'background-color',
          'color',
          'border-top-color',
          'border-radius',
          'font-size',
          'cursor',
          'box-shadow',
          'line-height',
          'padding-top',
          'padding-left', 'padding-right', 'padding-bottom', 'margin', 'font-family', 'font-weight',
          'border-top-width', 'border-bottom-color', 'border-bottom-width', 'outline', 'opacity',
          'white-space', 'max-width', 'min-width', 'overflow', 'display', 'height',
          'top', 'left', 'right', 'bottom', 'margin-left', 'margin-right', 'margin-top', 'margin-bottom',
        ].map((k) => [k, style.getPropertyValue(k)]),
      ),
    };
  };
  let start, timer, shownAfter;
  const bubble = () => document.querySelector('.workbench-hover,.monaco-hover');
  function reset() {
    clearInterval(timer);
    start = performance.now();
    shownAfter = null;
    timer = setInterval(() => {
      if (bubble()) {
        shownAfter = Math.round(performance.now() - start);
        clearInterval(timer);
      }
    }, 25);
  }
  // ref-dom collects the resolved theme variables and the visible corner/border geometry.
  function dump() {
    const root = document.querySelector('.monaco-workbench');
    const style = getComputedStyle(root);
    const colors = Object.fromEntries([...style].filter((n) => n.startsWith('--vscode-')).sort()
      .map((n) => [n, style.getPropertyValue(n).trim()]));
    const nodes = [], radii = [];
    function walk(element, depth) {
      const s = getComputedStyle(element);
      if (s.display === 'none') return;
      const b = box(element);
      if (b[2] > 0 && b[3] > 0 && s.visibility !== 'hidden') {
        const record = node(element);
        record.depth = depth;
        record.tag = element.tagName;
        record.id = element.id;
        delete record.text;
        if (!element.childElementCount) record.text = (element.textContent || '').trim().slice(0, 160);
        nodes.push(record);
        if (s.borderRadius && s.borderRadius !== '0px')
          radii.push({ index: nodes.length - 1, borders: [s.borderTopWidth, s.borderRightWidth,
            s.borderBottomWidth, s.borderLeftWidth] });
      }
      for (const child of element.children) walk(child, depth + 1);
      for (const child of element.shadowRoot?.children || []) walk(child, depth + 1);
    }
    walk(root, 0);
    return { colors, radii, nodes };
  }
  function menuDetails() {
    const roots = [document, ...[...document.querySelectorAll('.shadow-root-host')].map((e) => e.shadowRoot).filter(Boolean)];
    return roots.flatMap((root) => [...root.querySelectorAll('.context-view .monaco-menu')])
      .filter((m) => m.clientWidth && m.clientHeight).map((menu) => ({
        menu: node(menu), container: node(menu.closest('.context-view')), bar: node(menu.querySelector('.monaco-action-bar')),
        entries: [...menu.querySelectorAll('.actions-container > .action-item')].map((item) => {
          const label = item.querySelector('.action-label');
          if (label?.classList.contains('separator')) return { separator: true, rule: node(label) };
          const key = item.querySelector('.keybinding');
          return { label: label?.textContent, shortcut: key?.textContent || null,
            disabled: item.classList.contains('disabled'), submenu: !!item.querySelector('.submenu-indicator'),
            focused: item.classList.contains('focused'), action: node(item.querySelector('.action-menu-item')),
            labelBox: node(label), keybinding: node(key) };
        }),
      }));
  }
  function details([x, y]) {
    const target = document.elementFromPoint(x, y);
    const select = (s) => [...document.querySelectorAll(s)].filter((e) => e.clientWidth && e.clientHeight);
    return {
      target: node(target),
      menuDetails: menuDetails(),
      managedTarget: node(target?.closest('[custom-hover]')),
      hoverHTML: document.querySelector('.workbench-hover .hover-contents')?.innerHTML,
      deviceScale: devicePixelRatio,
      owner: node(target?.closest('[custom-hover],[role=button],.action-item,.monaco-list-row,.tab')),
      hover: node(bubble()),
      shownAfter,
      contents: node(document.querySelector('.hover-contents')),
      pointer: node(document.querySelector('.workbench-hover-pointer')),
      container: node(document.querySelector('.workbench-hover-container')),
      focusTarget: node(document.activeElement),
      theme: document.querySelector('.monaco-workbench')?.className,
      groups: select('.part.editor .editor-group-container').length,
      rows: select(
        '.tabs-list .monaco-list-row,.part.sidebar .pane-header,.quick-input-list .monaco-list-row,.search-view .monaco-list-row',
      )
        .slice(0, 50)
        .map((e) => ({
          ...node(e),
          expanded: e.getAttribute('aria-expanded'),
          checked: e.getAttribute('aria-checked'),
        })),
      active: document.hasFocus(),
    };
  }
  return { reset, details, dump };
}

export async function capture(c, plan, root, dir) {
  // On macOS /var is a symlink. js-debug otherwise opens a second copy of the
  // source under /private/var, changing the tab strip, breakpoints and toasts.
  if (c.folder === 'debug-node') root = fs.realpathSync(root);
  const ws = setup(root, c, 'vs');
  const exits = path.join(root, 'task-exits');
  if (c.userTasks) {
    // A silent success or a terminal closed on exit has no visible xterm row.
    // Observe only the four fixed fixture commands, without modifying tasks.json.
    fs.writeFileSync(path.join(root, '.zshenv'), `TRAPEXIT() {
  local code=$?
  (( ZSH_SUBSHELL == 0 )) || return
  case "$ZSH_EXECUTION_STRING" in
    'echo user task in workspace'|'echo quiet pass'|'echo closing'|'echo quiet fail; exit 3')
      print -r -- "$code $ZSH_EXECUTION_STRING" >> "$ZDOTDIR/task-exits" ;;
  esac
}
`);
  }
  const publisher = c.publisherInputs && await publisherReference(root);
  let app, page;
  const handles = new WeakMap();
  const observe = (message) => {
    if (!plan.requirements.includes(message)) plan.requirements.push(message);
  };
  async function open(locale = 'en-US', launch = plan) {
    app = await loadPlaywright()._electron.launch({
      executablePath: publisher?.executablePath || DEFAULT_VSCODE_BIN,
      timeout: 45000,
      cwd: ws,
      args: [
        ...(publisher ? [publisher.resources] : []),
        '--new-window',
        '--user-data-dir=' + root + '/profile',
        '--extensions-dir=' + root + '/extensions',
        ...(c.menus ? ['--enable-proposed-api=port.menus'] : []),
        '--locale=' + locale,
        '--force-color-profile=srgb',
        '--force-device-scale-factor=' + (plan.scale || 1),
        '--proxy-server=127.0.0.1:1',
        '--disable-background-networking',
        '--disable-backgrounding-occluded-windows',
        '--disable-renderer-backgrounding',
        '--disable-background-timer-throttling',
        ...(c.settings?.['workbench.startupEditor'] === 'welcomePage' ? [] : ['--skip-welcome']),
        '--use-mock-keychain',
        '--skip-release-notes',
        '--disable-updates',
        ...(c.settings?.['security.workspace.trust.enabled'] ? [] : ['--disable-workspace-trust']),
        ...plan.openPaths.map((f) => path.join(ws, f)),
      ],
      env: c.pty ? { ...environment(root), SHELL: '/bin/zsh', PATH: '/usr/bin:/bin:/usr/sbin:/sbin' } : environment(root),
    });
    const win = await app.firstWindow({ timeout: 35000 });
    if (publisher) await publisher.intercept(win);
    // Reload Window replaces the JS realm but keeps the same Playwright Page.
    win.on('framenavigated', (frame) => {
      if (frame === win.mainFrame()) handles.delete(win);
    });
    await win.waitForSelector('.part.titlebar', { timeout: 30000 });
    plan.version = await app.evaluate(({ app }) => app.getVersion());
    assert.equal(plan.version, '1.151.1');
    // A restored window may open at a different size from its first launch.
    launch.startupViewport = await win.evaluate(() => [innerWidth, innerHeight]);
    await app.evaluate(
      ({ BrowserWindow }, [w, h]) => BrowserWindow.getAllWindows()[0].setContentSize(w, h),
      plan.viewport,
    );
    const client = await win.context().newCDPSession(win);
    await client.send('Emulation.setDeviceMetricsOverride', {
      width: plan.viewport[0],
      height: plan.viewport[1],
      deviceScaleFactor: plan.scale || 1,
      mobile: false,
    });
    await client.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    await delay(200);
    assert.deepEqual(await win.evaluate(() => [innerWidth, innerHeight]), plan.viewport);
    assert.equal(await win.evaluate(() => devicePixelRatio), plan.scale || 1);
    await win.waitForTimeout(650);
    return win;
  }
  async function interact(e) {
    if (e.op === 'restart') {
      if (app) await closeReference(app);
      app = null;
      page = await open(e.locale, e);
      return;
    }
    if (e.op === 'refCache') return;
    if (e.op === 'key' && e.key === 'Meta+q') {
      // During auxiliary window teardown the main renderer can no longer answer CDP.
      await closeReference(app);
      app = null;
      return;
    }
    if (e.op === 'windows') {
      e.list = await app.evaluate(({ BrowserWindow }) =>
        BrowserWindow.getAllWindows().map((w) => ({ bounds: w.getBounds(), visible: w.isVisible() })),
      );
      return;
    }
    if (e.op === 'clipboard') throw Error('no system clipboard in the isolated runner');
    if (e.op === 'launch') {
      const paths = e.value.map((f) => path.join(ws, f));
      // Native delivery through the running app; never use the user's default profile.
      await app.evaluate(({ app }, files) => {
        for (const file of files) app.emit('open-file', { preventDefault() {} }, file);
      }, paths);
      observe('launch delivered as open-file');
      return;
    }
    const p = e.window === 'auxiliary' ? app.windows().find((w) => w !== page && !w.isClosed()) : page;
    if (!p || p.isClosed()) {
      observe('missing ' + (e.window || 'main') + ' window');
      e.missing = 'window';
      return;
    }
    if (e.op === 'frame') {
      const [x, y, width, height] = e.value;
      const handle = await app.browserWindow(p);
      await handle.evaluate((w, b) => w.setBounds(b), { x, y, width, height });
      return;
    }
    if (!handles.has(p))
      handles.set(p, { dom: await p.evaluateHandle(inspector), watch: await p.evaluateHandle(monitor) });
    const { dom, watch } = handles.get(p);
    const inspect = () => dom.evaluate((a, point) => a.state(point, 'upstream'), e.point);
    const [x, y] = e.point;
    if (e.phase === 'shot') {
      e.state = { ...(await inspect()), ...(await watch.evaluate((m, pt) => m.details(pt), e.point)) };
      if (c.locale) {
        e.state.language = await p.evaluate(() => ({
          locale: document.documentElement.lang,
          problemsMessage: document.querySelector('.part.panel .message-box-container')?.innerText.trim(),
          headings: [...document.querySelectorAll('.part.sidebar .pane-header')]
            .filter((el) => el.clientWidth && el.clientHeight).map((el) => el.innerText.trim()),
        }));
        if (e.name === 'palette') e.state.pickerRows = e.state.rows
          .filter((row) => row.name && row.cls.includes('monaco-list-row'))
          .map((row) => row.text.split('\n')[0]);
      }
      if (c.userTasks)
        e.state.taskExits = fs.existsSync(exits) ? fs.readFileSync(exits, 'utf8').trim().split('\n') : [];
      if (c.folder === 'debug-node') {
        e.state.debug = await p.evaluate(() => {
          const visible = (selector) => [...document.querySelectorAll(selector)].filter((el) => el.clientWidth && el.clientHeight);
          const frame = visible('.debug-top-stack-frame-line')[0];
          const lines = visible('.monaco-editor .line-numbers');
          const line = (marker) => Number(lines.find((el) =>
            Math.abs(el.getBoundingClientRect().top - marker.getBoundingClientRect().top) < 1)?.textContent) || null;
          return {
            controls: visible('.debug-toolbar .action-label').map((el) => el.getAttribute('aria-label') || el.className),
            line: frame ? line(frame) : null,
            file: visible('.tabs-container .tab.active')[0]?.innerText.trim(),
            breakpoints: visible('.glyph-margin-widgets .codicon-debug-breakpoint').map(line),
            warning: visible('.breakpoint-warning .codicon-warning').length > 0,
            hoverText: visible('.debug-hover-widget')[0]?.innerText.trim().slice(0, 400),
            hoverFind: visible('.debug-hover-widget input').some((el) => el.value === 'len'),
            suggestions: visible('.suggest-widget.visible .monaco-list-row').map((el) => el.innerText.trim()),
            rows: visible('.part.sidebar .monaco-list-row').map((el) => el.innerText.trim()).slice(0, 40),
          };
        });
      }
      if (publisher) {
        e.state.languageRows = await p.locator('.quick-input-widget:visible .monaco-list-row').allTextContents();
        e.state.publisherDialog = (await p.locator('.monaco-dialog-box:visible').allTextContents()).join(' ');
      }
      if (plan.captureProductIcon) {
        const icon = await p.evaluate(() => {
          const style = getComputedStyle(document.documentElement);
          const css = (part) => style.getPropertyValue('--vscode-icon-search-' + part).trim().replace(/['"]/g, '');
          return { searchIconFont: css('font-family'), searchIconCSS: css('content') };
        });
        Object.assign(e.state, icon);
        const hex = /^\\([0-9a-f]{1,6})$/i.exec(icon.searchIconCSS);
        e.state.searchIcon = hex ? parseInt(hex[1], 16) : icon.searchIconCSS.codePointAt(0);
      }
      if (c.id.startsWith('pixel/') && plan.scale === 2) {
        const dom = await watch.evaluate((m) => m.dump());
        assert(Object.keys(dom.colors).length && dom.nodes.length, 'empty DOM');
        writeJson(path.join(dir, 'dom.json'), dom);
      }
      const png = await p.screenshot({ path: path.join(dir, e.image), scale: 'device', timeout: 12000 });
      if (e.window !== 'auxiliary')
        assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], plan.viewport.map((n) => n * (plan.scale || 1)));
      return;
    }
    if (e.op === 'key') {
      if (e.key === 'Meta+c' || e.key === 'Meta+v') {
        observe('in-window copy/paste, isolated clipboard');
        if (e.key === 'Meta+c') plan.selection = await p.evaluate(() => String(window.getSelection()));
        else if (plan.selection) await p.keyboard.insertText(plan.selection);
        return;
      }
      try {
        await p.keyboard.press(e.key);
      } catch (err) {
        // Cmd+Shift+W can close the target between keydown and keyup.
        if (e.key !== 'Meta+Shift+w' || e.window !== 'auxiliary' || !p.isClosed()) throw err;
      }
    } else if (e.op === 'text') await p.keyboard.insertText(e.key);
    else if (e.op !== 'wait') {
      if (e.op === 'move' || e.op === 'down') await watch.evaluate((m) => m.reset());
      await p.mouse.move(x, y);
      if (e.op === 'scroll') await p.mouse.wheel(0, e.notches * 120);
      else if (e.op === 'down' || e.op === 'up') await p.mouse[e.op]({ button: e.button || 'left' });
      else if (e.op !== 'move') {
        e.before = await inspect();
        if (e.op === 'right' && /xterm|terminal-wrapper/.test(e.before.hit)) {
          observe('terminal canvas right-click may paste the system clipboard');
          e.missing = 'unsafe-paste';
          return;
        }
        await p.mouse.click(x, y, {
          button: e.op === 'right' ? 'right' : 'left',
          clickCount: e.op === 'double' ? 2 : 1,
          delay: 25,
        });
      }
    }
    if (e.wait) await delay(e.wait);
  }
  try {
    page = await open(c.locale);
    for (const e of plan.events) {
      if (typeof e.point === 'string') await resolveTarget(page, c.targets, e, plan.events[e.seq - 1]);
      // open() owns launch, first-window and workbench timeouts. Racing it
      // would let a late Electron process outlive the profile cleanup.
      if (e.op === 'restart') {
        await interact(e);
        continue;
      }
      if (!app && e.op === 'wait' && !e.phase) {
        await delay(e.wait);
        continue;
      }
      let timer;
      try {
        const timeout = new Promise((_, reject) => {
          timer = setTimeout(() => reject(Error('timed out at step ' + e.index)), 15000 + e.wait);
        });
        await Promise.race([interact(e), timeout]);
      } finally {
        clearTimeout(timer);
      }
    }
  } finally {
    publisher?.close();
    if (app) await closeReference(app);
  }
}
