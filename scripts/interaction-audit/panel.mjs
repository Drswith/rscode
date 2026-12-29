import assert from 'node:assert/strict';

export const controlScenes = ['search', 'replace', 'find', 'findReplace', 'results', 'scm', 'extensions', 'debug'];
export const panelScenes = [...controlScenes, 'terminalToolbar', 'terminal', 'multi', 'splitTerminal',
  'problems', 'output', 'console', 'shell', 'statusWithPanel'];

export function seam(targets) {
  const find = (pattern) => targets.find((t) => t.role === 'button' && pattern.test(t.name));
  const add = find(/^New Terminal/), dropdown = find(/^Launch Profile/);
  const spans = (t) => t.runs.filter((r) => r.axis === 'x' && r.inside);
  const x = Math.max(...spans(add).map((r) => r.end));
  assert.equal(x + 1, Math.min(...spans(dropdown).map((r) => r.from)), 'terminal split-button seam');
  return [[dropdown, x + 1], [add, x]];
}

export async function recordPanel({ plan, base, step, api, enter, targets, scan, scope }) {
  const { scene } = plan;
  if (!panelScenes.includes(scene)) return;
  const button = (pattern) => targets.find((t) => t.role === 'button' && pattern.test(t.name));
  async function click(t, x = t.point[0], cancel = false) {
    // A warm tooltip from the previous toolbar can cover the next row.
    await step('move', 220, [704, 730]);
    await enter(t);
    const point = [x, t.point[1]];
    await step('move', 120, point);
    if (!await api.evaluate((a, v) => a.matches(v), { ...t, point })) {
      const { hit, label } = await api.evaluate((a, p) => a.state(p), point);
      assert.fail('stale control: ' + t.name + ' at ' + point + ' hit ' + hit + ' ' + label);
    }
    await step('wait', 0, point, '', 'ready', t, true);
    await step('down', 65, point, '', 'press', t, true);
    if (cancel) {
      const end = [704, 730];
      await step('move', 145, end, '', 'drag', t, true);
      return step('up', 290, end, '', 'cancel', t, true);
    }
    return step('up', 520, point, '', 'release', t, true);
  }
  const escape = (t) => step('key', scene === 'console' ? 470 : 250, undefined, 'Escape', 'escape', t, true);
  if (controlScenes.includes(scene)) {
    const target = (pattern) => targets.find((t) => pattern.test(t.name));
    async function type(t, key, value) {
      await click(t);
      const result = await step('text', 820, t.point, value, 'typed', t, true);
      assert.equal(result.controls[key], value, 'input ' + key);
    }
    async function toggle(t, key) {
      // Header actions occupy the centre on hover. Hit the title near the left.
      const x = t.rect[2] > 80 ? t.rect[0] + 43 : t.point[0];
      const result = await click(t, x);
      assert.equal(result.controls[key], !base.controls[key], key);
      const next = (await scan(scope)).targets.find((v) => v.name === t.name);
      assert(next, 'lost toggle ' + t.name);
      assert.equal((await click({ ...next, owner: t.owner }, x)).controls[key], base.controls[key], key);
    }
    if (scene === 'debug') {
      // Never release a pointer over a launch action.
      const launch = targets.filter((t) => t.kind.includes('monaco-text-button'));
      assert(launch.length >= 3);
      for (const t of launch) await click(t, t.point[0], true);
    } else if (scene === 'extensions') {
      for (const name of ['Popular Section', 'Installed Section', 'Recommended Section']) await toggle(target(new RegExp('^' + name + '$')), name);
    } else if (scene === 'scm') {
      await toggle(target(/^Changes$/), 'changes');
      await toggle(target(/^Changes Section$/), 'Changes Section');
      await toggle(target(/^Graph Section$/), 'Graph Section');
      await type(targets.find((t) => t.kind.startsWith('view-lines.')), 'message', 'draft');
    } else if (scene === 'results') {
      const rows = targets.filter((t) => t.role === 'treeitem' && t.name.includes(' at column '));
      assert.equal(rows.length, 3);
      // Cycle through all matches before returning to the same row. A stale
      // selection must not pass a second click on a different part of that row.
      for (const part of ['monaco-tl-twistie', 'SPAN', 'findInFileMatch']) for (const row of rows) {
        const region = row.runs.find((r) => r.axis === 'x' && r.inside && r.hit === part);
        assert(region, 'missing match region ' + part);
        const { selection, file } = (await click(row, Math.floor((region.from + region.end) / 2))).controls;
        assert.equal(file, 'app.ts');
        assert.match(selection, /Ln \d+, Col \d+ \(5 selected\)/);
      }
    } else {
      await toggle(target(/^Toggle Replace$/), 'replaceOpen');
      if (!scene.startsWith('find')) await toggle(target(/^Toggle Search Details$/), 'filtersOpen');
      if (scene === 'replace') {
        await type(target(/^files to include$/), 'include', 'src');
        await type(target(/^files to exclude$/), 'excludePattern', 'test');
      }
      if (base.controls.replaceOpen) await type(target(/^Replace(:|$)/), 'replacement', 'hello');
      if (scene !== 'find') await type(target(/^(Find$|Search:)/), 'term', 'greet');
      if (scene === 'replace') {
        const t = target(/^files to include$/);
        const field = (await scan(scope)).targets.find((v) => v.name === t.name);
        assert.equal((await click({ ...field, owner: t.owner })).controls.matches, 3);
        await step('key', 100, field.point, 'Meta+a');
        const result = await step('text', 1050, field.point, 'src/', 'typed', t, true);
        assert.equal(result.controls.include, 'src/');
        assert.equal(result.controls.matches, 3);
      }
      if (scene === 'find') {
        await click(button(/^Next Match/));
        await click(button(/^Previous Match/));
      }
    }
  } else if (scene === 'shell' || scene === 'statusWithPanel') {
    const pickers = targets.filter((t) => t.role === 'button' && t.zone === 'statusbar' &&
      /^(Spaces:|UTF-8$|LF$|Ln |TypeScript$)|Checkout Branch/.test(t.name));
    assert(pickers.length >= 5, 'missing status bar pickers');
    for (const t of pickers) {
      const [x,, w] = t.rect;
      for (const px of [x + 3, x + w - 4]) {
        const state = await click(t, px);
        assert(state.quick, 'picker not opened: ' + t.name);
        assert(!(await escape(t)).quick, 'picker stayed open: ' + t.name);
      }
    }
    const problems = button(/^No Problems$/);
    assert.equal((await click(problems)).tab, 'Problems');
    assert(!(await click(problems)).panel, 'status bar did not close Problems');
  } else if (scene === 'terminalToolbar') {
    const [open, add] = seam(targets);
    assert((await click(...open)).menus.length, 'profile menu missing at seam');
    await escape(open[0]);
    assert.equal((await click(...add)).terminalsCount, 2, 'new terminal at seam');
  } else if (scene === 'terminal') {
    assert.equal((await click(button(/^Split Terminal/))).panes, 2);
  } else if (scene === 'multi' || scene === 'splitTerminal') {
    const rows = targets.filter((t) => t.role === 'listitem' && /^Terminal \d/.test(t.name));
    assert.equal(rows.length, 2);
    // Split tabs have an extra hit on the branch glyph before the icon.
    const parts = rows.map((row) => row.runs.filter((r) => r.axis === 'x' && r.inside &&
      /monaco-highlighted-label|codicon-terminal/.test(r.hit)));
    for (const spans of parts) assert(spans.length >= (scene === 'multi' ? 2 : 3));
    assert.equal(parts[0].length, parts[1].length);
    for (let j = 0; j < parts[0].length; j++) {
      for (const [i, row] of rows.entries()) {
        const span = parts[i][j];
        const state = await click(row, Math.floor((span.from + span.end) / 2));
        assert.equal(state.terminalSelection, i, 'terminal tab selection');
      }
    }
    const row = scene === 'multi' ? rows[0] : rows[1];
    const split = targets.find((t) => t.reveal && /^Split \(/.test(t.name) && t.point[1] === row.point[1]);
    assert.equal((await click(split)).terminalsCount, 3);
  } else if (scene === 'console') {
    const t = button(/Debug Console: Focus Find/);
    assert((await click(t)).consoleFind, 'Debug Console Find missing');
    assert(!(await escape(t)).consoleFind, 'Debug Console Find still visible');
  } else {
    const table = scene === 'problems';
    const t = button(table ? /^View as Table/ : /^Turn Auto Scrolling Off/);
    const key = table ? 'problemTable' : 'outputLocked';
    assert.equal((await click(t))[key], true);
    const toggle = (await scan(scope)).targets.find((v) => v.role === 'button' &&
      (table ? /^View as Tree/ : /^Turn Auto Scrolling On/).test(v.name));
    assert.equal((await click({ ...toggle, owner: t.owner }))[key], false);
  }
}

// Independently reject incomplete traces even if replaying every retained event succeeded.
export function checkPanelClicks(scene, targets, ready, events) {
  if (!panelScenes.includes(scene)) return;
  if (controlScenes.includes(scene)) {
    const hits = (phase) => events.filter((e) => e.phase === phase && e.image);
    const minimum = { search: 8, replace: 16, results: 12, find: 7, findReplace: 8, scm: 7, debug: 3, extensions: 6 };
    assert(ready.length >= minimum[scene], 'missing control presses: ' + scene);
    const wanted = { search: ['term'], replace: ['include', 'excludePattern', 'replacement', 'term'],
      findReplace: ['replacement', 'term'], scm: ['message'] }[scene] ?? [];
    for (const key of wanted)
      assert(hits('typed').some((e) => e.input && e.observed[0].controls[key] === e.input),
        'missing typed value: ' + key);
    for (const t of targets) {
      const key = scene + '/' + t.owner;
      if (!t.disabled && t.kind.includes('monaco-custom-toggle')) {
        const before = ready.find((e) => e.key === key);
        const after = hits('release').find((e) => e.key === key);
        const restored = hits('restore').find((e) => e.key === key);
        assert(before?.vs.selected && after && restored && before.vs.selected !== after.vs.selected &&
          restored.vs.selected === before.vs.selected, 'incomplete checkbox: ' + t.name);
      }
      if (scene === 'results' && t.role === 'treeitem' && t.name.includes(' at column ')) {
        const selections = hits('release').filter((e) => e.key === key);
        assert.equal(new Set(selections.map((e) => e.point.join())).size, 3, 'missing result region');
        assert.equal(new Set(selections.map((e) => e.observed[0].controls.selection)).size, 1,
          'inconsistent selection within a result');
      }
      if (scene === 'debug' && t.kind.includes('monaco-text-button'))
        assert(hits('cancel').some((e) => e.key === key) && !hits('release').some((e) => e.key === key),
          'missing drag-off: ' + t.name);
    }
    if (scene === 'replace') {
      const filters = hits('typed').filter((e) => e.observed[0].controls.matches === 3);
      for (const pattern of ['src', 'src/']) assert(filters.some((e) =>
        e.observed[0].controls.include === pattern && e.observed[0].controls.term === 'greet'),
        'missing directory filter: ' + pattern);
    }
    if (scene === 'results') assert.equal(new Set(hits('release').filter((e) =>
      e.observed[0].controls.selection.includes('5 selected')).map((e) => e.observed[0].controls.selection)).size, 3,
      'missing result selection');
    // A paired PNG cannot establish that a control's value was sampled.
    if (scene !== 'debug') {
      for (const e of [...hits('base'), ...ready, ...hits('release'), ...hits('typed'), ...hits('restore')]) {
        const [vs, rs] = e.observed ?? [];
        assert(vs?.controls && rs?.controls, 'missing control state: ' + e.key);
        if (e.issues.includes('uncertain')) continue;
        for (const field of Object.keys(vs.controls)) {
          // Kept as unobserved in the report until the corresponding controls exist.
          if (field === 'find-selection' || field === 'edit-code') continue;
          assert(rs.controls[field] != null, 'unsampled control: ' + e.key + ' ' + field);
        }
      }
    }
    return;
  }
  const minimum = { multi: 5, splitTerminal: 7, terminal: 1, console: 1 }[scene] ?? 2;
  assert(ready.length >= minimum, 'missing panel presses: ' + scene);
  if (scene === 'terminalToolbar') {
    for (const [t, x] of seam(targets))
      assert(ready.some((e) => e.key === scene + '/' + t.owner && e.point[0] === x),
        'missing seam press: ' + x);
  }
  if (scene === 'shell' || scene === 'statusWithPanel') {
    const pairs = new Map();
    for (const e of ready) {
      if (!pairs.has(e.key)) pairs.set(e.key, new Set());
      pairs.get(e.key).add(e.point.join());
    }
    assert([...pairs.values()].filter((v) => v.size >= 2).length >= 5 &&
      ready.filter((e) => e.target === 'No Problems').length === 2, 'missing status bar presses');
  }
}
