import { readFileSync, existsSync, writeFileSync, mkdirSync } from 'node:fs';
import assert from 'node:assert/strict';
import path from 'node:path';
import { menuCheck, compare } from '../interaction-audit/report.mjs';
import { cases, debugHits } from './catalog.mjs';
import { probeCases, verifyTarget } from './probes.mjs';
import { makePlan, identity, scale } from './protocol.mjs';
import { revision } from './cases.mjs';

const read = (file) => JSON.parse(readFileSync(file, 'utf8'));
const names = (items) => items.map((s) => s.replace(/\s+/g, ' ').trim());
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const languageLabels = {
  en: { search: 'Search', problems: 'Problems' },
  nb: { explorer: 'Utforsker', search: 'Søk', problems: 'Problemer', headings: ['workspace', 'Disposisjon', 'Tidslinje'] },
  pl: { explorer: 'Eksplorator', search: 'Wyszukaj', problems: 'Problemy', headings: ['workspace', 'Konspekt', 'Oś Czasu'] },
};
const pane = (s) =>
  s
    ?.replace(/[^a-z0-9]/gi, '')
    .toLowerCase()
    .replace(/^runanddebug.*/, 'debug') || '';

export function differences(v, r) {
  const fields = {};
  const compareField = (k, a, b) => {
    if (!same(a, b)) fields[k] = [a, b];
  };
  for (const k of ['quick', 'find', 'notifications', 'auxiliary', 'groups']) compareField(k, v[k], r[k]);
  // Compare pane identity independently from the text drawn inside it.
  const labels = languageLabels[v.language?.locale];
  const side = labels && (['explorer', 'search'].find((k) => labels[k] === v.side));
  compareField('side', side || pane(v.side), pane(r.side));
  compareField('panel', !!v.panel, !!r.panel);
  if (v.panel && r.panel) {
    if (v.panel.some((x, i) => Math.abs(x - r.panel[i]) > 1)) fields.panelRect = [v.panel, r.panel];
    // The DOM combines the tab name and Problems badge. cpui paints them separately.
    const problems = /^Problems(?:\s+(\d+))?$/i.exec(labels && v.tab === labels.problems ? 'Problems' : v.tab);
    compareField('panelTab', problems ? 'problems' : pane(v.tab), pane(r.tab));
    if (problems && pane(r.tab) === 'problems') {
      const [x, y, w] = r.panel;
      const header = r.labels?.filter(([, [left, top]]) =>
        left >= x && left < x + w && top >= y && top < y + 35);
      const index = header?.findIndex(([text]) => text.toLowerCase() === 'problems' || text === labels?.problems);
      const next = index >= 0 && header[index + 1]?.[0];
      compareField('problemsBadge', problems[1] || null, /^\d+$/.test(next) ? next : null);
    }
    if (v.focusTarget?.cls.includes('xterm-helper-textarea'))
      compareField('terminalFocused', true, r.terminalFocused);
    const sessions = v.rows?.filter((row) => /terminal/.test(row.cls + ' ' + row.name?.toLowerCase()));
    if (pane(v.tab) === 'terminal' && sessions?.length > 1)
      compareField('terminalSessions', sessions.length, r.terminals);
  }
  // The DOM enumerates all groups. The replay exposes only the active group's tabs.
  if (v.groups === 1 && r.groups === 1) compareField('tabs', names(v.tabs), names(r.tabs || []));
  if (v.modal.some((s) => /settings|keyboard shortcuts/i.test(s)) || r.modal)
    compareField(
      'preferences',
      v.modal.some((s) => /settings|keyboard shortcuts/i.test(s)),
      r.modal,
    );
  compareField('menu', v.menus.length, r.menu ? (r.submenu ? 2 : 1) : 0);
  if (v.menus.length && r.menu) {
    const { matched, ...diff } = menuCheck(v.menus[0].items, r.menuRows, v.menus[0].rect, r.menu);
    for (const [k, a] of Object.entries(diff)) if (a.length) fields['menu.' + k] = a;
    const entries = v.menuDetails?.[0]?.entries;
    if (entries && r.menuEntries) {
      const groups = (list) => list.flatMap((x, i) => x.separator ? [i] : []);
      compareField('menu.separators', groups(entries), groups(r.menuEntries));
      compareField('menu.focus', entries.find((x) => x.focused)?.label ?? null,
        r.menuEntries[r.menuFocus]?.label ?? null);
      for (const k of ['shortcut', 'submenu']) {
        const mismatches = [];
        for (const x of entries) {
          if (!x.label) continue;
          const other = r.menuEntries.find((y) => y.label === x.label);
          if (other && (x[k] || null) !== (other[k] || null))
            mismatches.push([x.label, x[k] || null, other[k] || null]);
        }
        if (mismatches.length) fields['menu.' + k] = mismatches;
      }
    }
  }
  compareField('tooltip', !!v.tip, r.tooltip);
  if (v.tip && r.tooltip && r.labels) {
    const content = v.tip.split('\n')[0].replace(/(…|\.{3})$/, '');
    // cpui paints the shortcut with its own style immediately after the title.
    const found = r.labels.some(([label, box], i) => {
      if (label.includes(content)) return true;
      const next = r.labels[i + 1];
      return box && next && Math.abs(box[1] - next[1][1]) <= 1 &&
        Math.abs(box[0] + box[2] - next[1][0]) <= 1 && (label + next[0]).includes(content);
    });
    if (content && !found) fields.hoverLabel = [content, null];
    if (v.pointer && r.lastCaret) {
      const direction = { top: 'Bottom', bottom: 'Top', left: 'Right', right: 'Left' };
      const side = v.pointer.cls.split(' ').find((s) => s in direction);
      compareField('hoverSide', direction[side], r.lastCaret[2]);
    }
  }
  if (v.tip && r.tooltip && v.shownAfter != null && r.shownAfter != null)
    compareField('hoverMs', v.shownAfter, r.shownAfter);
  if (compare({ state: v, phase: 'center' }, r, false).includes('pointer'))
    fields.cursor = [v.cursor, r.cursor];
  if (v.searchIcon !== undefined) compareField('searchIcon', v.searchIcon, r.searchIcon);
  if (r.themeApplied === false) fields.theme = [r.requestedTheme, r.themeLabel];
  return fields;
}

const userTask = '0 echo user task in workspace';
const exits = {
  palette: [], 'run-task': [], 'run-task-filtered': [],
  'user-task-ran': [userTask], 'rerun-palette': [userTask], 'user-task-reran': [userTask, userTask],
  'quiet-pass-ran': ['0 echo quiet pass'],
  'close-when-done-ran': ['0 echo quiet pass', '0 echo closing'],
  'quiet-fail-ran': ['0 echo quiet pass', '0 echo closing', '3 echo quiet fail; exit 3'],
};
const taskLabels = {
  [userTask]: 'hello from the profile', '0 echo quiet pass': 'quiet pass',
  '0 echo closing': 'close when done', '3 echo quiet fail; exit 3': 'quiet fail',
};

// Compare actual painted content in addition to the presence of the host view.
export function fixtureFields(id, e, r, previous) {
  const result = {};
  const text = r.labels.map(([s]) => s);
  const check = (key, a, b) => {
    if (a !== b) result[key] = [a, b];
  };
  if (e.state.taskExits) {
    assert(r.task && Number.isInteger(r.task.revision), 'missing task observation');
    if (e.name.startsWith('run-task'))
      check('profileTaskRow', true, text.join('').includes(taskLabels[userTask]));
    const command = e.state.taskExits.at(-1);
    if (command) {
      check('taskLabel', taskLabels[command], r.task.label);
      check('taskExit', command.startsWith('0 ') ? 'Succeeded (exit 0)' : 'Exited with code 3', r.task.exit);
      if (e.name === 'user-task-reran')
        check('taskReran', true, r.task.revision > previous.task.revision && !!r.task.exit);
    }
  }
  const debug = e.state.debug;
  if (debug) {
    assert(r.debug && typeof r.debug.status === 'string', 'missing debug observation');
    if (e.name === 'f9') check('gutterBreakpoint', true, r.debug.breakpoints.includes('math.test.js:1'));
    else if (e.name === 'picker') check('lazyLaunchRow', true, text.join('').includes('Launch lazy.js'));
    else if (debug.line) {
      check('debugStatus', 'Stopped', r.debug.status);
      check('pausedSource', debug.file, r.debug.location?.[0] ?? null);
      check('pausedLine', debug.line, r.debug.location?.[1] ?? null);
    }
  }
  const { language, side, tab, pickerRows } = e.state;
  if (language) {
    assert(Number.isInteger(r.catalogSize) && r.catalogSize >= 0 && Array.isArray(r.sideLabels), 'missing language observation');
    check('locale', language.locale, r.locale);
    check('translationCatalog', language.locale !== 'en', r.catalogSize > 0);
    check('sideTitle', side, r.sideLabels[0]);
    if (language.headings.length) {
      const painted = [r.sideLabels[1], ...r.sideLabels.slice(-2)];
      if (!same(language.headings, painted)) result.explorerSections = [language.headings, painted];
    }
    if (language.problemsMessage && r.panel) {
      const [x, y, w, h] = r.panel;
      const panel = r.labels.filter(([, [left, top]]) => left >= x && left < x + w && top >= y && top < y + h);
      check('panelTitle', tab, panel.find(([, [, top]]) => top < y + 35)?.[0]);
      check('problemsMessage', language.problemsMessage, panel.find(([, [, top]]) => top >= y + 35)?.[0]);
    }
    if (pickerRows && !same(pickerRows, r.pickerRows)) result.paletteRows = [pickerRows, r.pickerRows];
  }
  if (id === 'steps/trusted-publisher' || id === 'extensions/ui-display-language') {
    assert(Number.isSafeInteger(r.packageRequests) && r.packageRequests >= 0, 'missing VSIX observation');
    check('packageRequestsBeforeTrust', 0, r.packageRequests);
    if (e.name === 'dialog') {
      check('publisherPrompt', true, text.some((s) => /trust publisher/i.test(s)));
    } else {
      check('germanLanguageOption', true, text.some((s) => s.includes('Deutsch')));
    }
  }
  if (id === 'ui-pair/m11/scm-panes') {
    for (const [name, content] of [
      ['Graph', 'Update notes'],
      ['Changes', 'Commit'],
    ]) {
      const row = e.state.rows.find((row) => row.text.startsWith(name));
      if (!row) continue;
      check(name + '.expanded', row.expanded === 'true', text.includes(content));
      if (name === 'Graph') check('Graph.auto', row.text.includes('Auto'), text.includes('Auto'));
    }
  }
  if (id === 'ui-pair/m12/search-replace') {
    const rows = e.state.rows.map((row) => row.text);
    const total = rows.find((row) => row.startsWith('notes.txt\n'))?.split('\n')[1];
    if (total)
      check(
        'results',
        Number(total),
        Number.parseInt(text.find((s) => /^\d+ results? in /.test(s)) || '0', 10),
      );
    check(
      'replacementPreviews',
      rows.filter((s) => s.includes('theTHE')).length,
      text.filter((s) => s === 'THE').length,
    );
  }
  return result;
}
export function preconditions(c, e) {
  const v = e.state,
    missing = [];
  if (c.locale) {
    const expected = e.name === 'english' ? 'en' : c.locale;
    const labels = languageLabels[expected];
    const explorer = e.name === 'explorer', palette = e.name === 'palette';
    const problems = ['problems', 'palette', 'english'].includes(e.name);
    if (v.language?.locale !== expected || v.side !== (explorer ? labels.explorer : labels.search) ||
        (explorer && !same(v.language.headings, labels.headings))) missing.push('localized workspace ' + expected);
    if (!!v.panel !== problems || (problems && (v.tab !== labels.problems || !v.language?.problemsMessage)))
      missing.push('localized Problems panel');
    if (v.quick !== palette || (palette && !v.pickerRows?.length)) missing.push('localized command palette');
  }
  if (c.userTasks) {
    if (!exits[e.name] || !same(v.taskExits, exits[e.name])) missing.push('profile task exit sequence');
    if (e.name.startsWith('run-task') && (!v.quick || !v.rows.some((r) => r.text.startsWith(taskLabels[userTask]))))
      missing.push('profile task in picker');
    const terminal = ['user-task-ran', 'rerun-palette', 'user-task-reran', 'quiet-fail-ran'].includes(e.name);
    if (terminal ? pane(v.tab) !== 'terminal' || v.terminals !== 1 : v.panel || v.terminals)
      missing.push('task terminal presentation');
  }
  if (c.folder === 'debug-node') {
    const d = v.debug;
    if (e.name === 'f9') {
      if (d?.file !== 'math.test.js' || !d.breakpoints.includes(1)) missing.push('math.test.js:1 breakpoint');
    } else if (e.name === 'picker') {
      if (!v.quick || !v.rows.some((r) => r.text.startsWith('Launch lazy.js'))) missing.push('debug picker');
    } else {
      const [file, line] = /lazy-variable|quick-access/.test(c.id) ? ['lazy.js', 9] :
        c.id.endsWith('/memory') ? ['memory.js', 4] : ['app.js', 5];
      if (d?.file !== file || d.line !== line ||
          !['Continue', 'Step Over', 'Step Into', 'Step Out', 'Restart', 'Stop']
            .every((key) => d.controls.some((s) => s.startsWith(key + ' ('))))
        missing.push('paused debug toolbar at ' + file + ':' + line);
    }
    const item = (pattern) => v.menus.some((m) => m.items.some((i) => pattern.test(i.name)));
    if (e.name === 'frame-menu' && !item(/Restart Frame|Copy Call Stack/)) missing.push('stack frame context menu');
    if (e.name === 'variables-menu' && !item(/Add to Watch/)) missing.push('variable context menu');
    if (e.name === 'watch-menu' && !item(/Edit Expression/)) missing.push('watch expression menu');
    if ((e.name === 'watch' || e.name === 'watch-menu') && !d?.rows.some((s) => s.startsWith('numbers =')))
      missing.push('watch expression numbers');
    if (e.name === 'locals' && !d?.rows.some((s) => s.startsWith('numbers ='))) missing.push('expanded local variables');
    if (e.name === 'eye-hover' && v.tip !== 'Click to expand') missing.push('lazy variable evaluation icon');
    if (e.name === 'hover' && !d?.hoverText?.includes(c.id.endsWith('/lazy-variable') ? 'size' : 'length'))
      missing.push('debug variable hover');
    if (e.name === 'hover-find' && !d?.hoverFind) missing.push('find len inside debug hover');
    if (e.name === 'hint' && !d?.warning) missing.push('unverified breakpoint warning');
    if (e.name === 'repl-completions' && !d?.suggestions?.length) missing.push('debug console suggestions');
  }
  if (c.publisherInputs) {
    const rows = v.languageRows;
    if (e.name === 'dialog') {
      if (v.quick || !v.publisherDialog?.includes('Do you trust the publisher "MS-CEINTL"?') ||
          !v.publisherDialog.includes('Trust Publisher & Install') || !v.publisherDialog.includes('Cancel'))
        missing.push('MS-CEINTL publisher confirmation');
    } else if (!v.quick || !rows?.some((t) => t.startsWith('Deutsch(de)')) ||
        (e.name === 'typed' ? rows.length !== 1 : !rows.some((t) => t.startsWith('English(en)'))))
      missing.push('Open VSX language picker');
  }
  const icons = c.settings?.['workbench.productIconTheme'];
  if (icons) {
    const [font, glyph] = icons === 'fluent-icons' ? ['pi-fluent-icons', 0x2711] : ['pi-fixture', 0xeb59];
    if (v.searchIconFont !== font || v.searchIcon !== glyph) missing.push('active product icon theme ' + icons);
  }
  if (c.window === 'quickopen' && !v.quick) missing.push('Quick Open');
  if (c.window === 'find' && !v.find) missing.push('Find');
  if (['split', 'panel'].includes(c.window) && v.groups !== 2) missing.push('two groups');
  if (c.window === 'panel' && pane(v.tab) !== 'terminal') missing.push('Terminal');
  if (c.id === 'ui-pair/m11/scm-panes' && e.name.endsWith('-collapsed')) {
    const title = e.name.split('-')[0];
    if (!v.rows.some((row) => row.text.toLowerCase().startsWith(title) && row.expanded === 'false'))
      missing.push(title + ' not collapsed');
  }
  if (c.id === 'ui-pair/m11/tab-hover' && v.tabs.length !== 3) missing.push('three editor tabs');
  if (c.id === 'ui-pair/m12/search-replace' && !v.rows.some((r) => r.text === 'notes.txt\n4'))
    missing.push('four matches in notes.txt');
  if (
    c.id === 'ui-pair/m12/terminal-tab-list-menu' &&
    e.name === 'tab-list-menu' &&
    !v.menus[0]?.items.some((i) => i.name === 'Hide Tabs')
  )
    missing.push('empty terminal list context menu');
  return missing;
}
function checkImage(dir, file, viewport) {
  const data = readFileSync(path.join(dir, file));
  assert.equal(data.toString('hex', 0, 8), '89504e470d0a1a0a', file);
  const size = [data.readUInt32BE(16), data.readUInt32BE(20)];
  if (viewport) assert.deepEqual(size, viewport, file);
  else assert(size.every((n) => n > 0 && n <= 8192), file);
  assert.equal(data.toString('ascii', data.length - 8, data.length - 4), 'IEND', file);
}
export function windowInputs(events, samples) {
  const expected = events.filter((e) => e.window !== 'auxiliary' && ['key', 'up', 'wait'].includes(e.op));
  assert.deepEqual(samples.map((s) => s.seq), expected.map((e) => e.seq), 'missing window input');
  let requests = 0;
  for (const s of samples) {
    assert(Number.isSafeInteger(s.openRequests) && s.openRequests >= 0);
    requests += s.openRequests;
  }
  return { samples: samples.length, requests };
}

export function startupViewport(base) {
  assert.equal(base.initialSize, undefined, 'unexpected replay launch size');
  const size = base.startupViewport;
  if (size === undefined) {
    // Earlier traces without a visible panel are still safe to compare.
    assert(base.op !== 'restart' && !base.events?.some((e) => e.state?.panel), 'missing pre-resize viewport');
    return null;
  }
  assert(Array.isArray(size) && size.length === 2 && size.every((x) => Number.isInteger(x) && x > 0));
  return size;
}

function checkCase(c, root) {
  const dir = path.join(root, c.id),
    plan = makePlan(c),
    key = identity(c, plan);
  const planned = plan.events.filter((e) => e.phase === 'shot');
  const item = {
    id: c.id,
    source: c.source,
    planned: planned.length,
    shots: [],
    errors: [],
    requirements: [],
  };
  try {
    const result = read(dir + '/result.json'),
      base = read(dir + '/baseline.json');
    for (const record of [result, base]) {
      assert.equal(record.identity, key, 'stale inputs');
      assert.equal(record.id, c.id);
      assert.equal(record.excluded, c.excluded);
    }
    assert.equal(base.revision, revision);
    if (result.cached) {
      assert(!c.steps.some((e) => e.refCache === false), 'time-sensitive fixture was cached');
      item.cached = true;
    }
    assert.deepEqual(base.viewport, plan.viewport);
    assert.equal(base.scale, plan.scale);
    assert.deepEqual(base.targets, plan.targets);
    assert.equal(base.pty, plan.pty);
    assert.equal(base.menus, plan.menus);
    assert.equal(base.locale, plan.locale);
    assert.equal(base.packHash, plan.packHash);
    assert.equal(base.events.length, plan.events.length);
    for (const [i, e] of plan.events.entries()) {
      const dynamic = typeof e.point === 'string';
      if (dynamic) verifyTarget(c.targets, e, base.events[i], base.events[i - 1]);
      for (const [k, x] of Object.entries(e))
        if (k !== 'state' && !(dynamic && k === 'point'))
          assert.deepEqual(base.events[i][k], x, 'changed input ' + i + ' ' + k);
    }
    if (c.excluded) {
      item[c.blocked ? 'blocked' : 'excluded'] = c.excluded;
      return item;
    }
    for (const reason of [base.referenceError, result.referenceError, result.replayError])
      if (reason && !item.errors.includes(reason)) item.errors.push(reason);
    assert.equal(base.version, '1.151.1');
    item.startupViewport = startupViewport(base);
    let launch = item.startupViewport ?? plan.viewport;
    const launches = base.events.map((e) => {
      if (e.op === 'restart') launch = startupViewport(e);
      return launch;
    });
    item.requirements = base.requirements;
    item.missed = base.events.filter((e) => e.missing).map((e) => ({ seq: e.seq, reason: e.missing }));
    if (existsSync(dir + '/unavailable.json')) item.unavailable = read(dir + '/unavailable.json');
    if (base.events.some((e) => e.window === 'auxiliary' || e.key === 'Meta+Shift+n'))
      item.windowInputs = windowInputs(base.events, read(dir + '/window-inputs.json'));
    const rs = read(dir + '/replay.json');
    assert.deepEqual(
      rs.map((r) => r.seq),
      planned.map((e) => e.seq),
      'missing, repeated or unordered shots',
    );
    const physical = plan.viewport.map((n) => n * scale);
    const total = physical[0] * physical[1];
    for (const [i, expected] of planned.entries()) {
      const e = base.events[expected.seq],
        r = rs[i],
        v = e.state;
      const shot = { name: e.name, seq: e.seq, point: e.point };
      item.shots.push(shot);
      try {
        assert.deepEqual(r.point, e.point);
        if (e.missing === 'window' || r.unavailable) {
          assert.equal(e.window, 'auxiliary', 'unexpected unavailable shot');
          shot.unavailable = e.missing ? 'VS Code 也未找到次窗口' : r.unavailable;
          if (!e.missing) {
            assert.equal(e.image, 'vs-' + e.seq + '.png');
            // The native auxiliary frame can be resized independently of the main viewport.
            checkImage(dir, e.image);
            shot.referenceOnly = true;
          }
          continue;
        }
        assert.equal(r.image, 'rs-' + e.seq + '.png');
        assert.deepEqual(r.startupViewport, launches[e.seq], 'replay launch viewport');
        if (scale === 2) assert.equal(v.deviceScale, scale, 'reference device scale');
        if (c.targets) {
          assert(v.target?.box, 'reference point missed');
          if (c.id.startsWith('probe/contextmenu/')) {
            const closed = e.name.endsWith('-closed');
            assert.equal(v.menuDetails.length, closed ? 0 : 1, 'reference menu state');
            if (!closed) assert(v.menuDetails[0].entries.some((item) => item.label));
          }
        }
        assert.equal(r.pixeldiff.image, 'diff-' + e.seq + '.png');
        for (const file of [e.image, r.image, r.pixeldiff.image]) checkImage(dir, file, physical);
        const { different, antiAliased, threshold } = r.pixeldiff;
        assert.equal(threshold, 0);
        assert(
          [different, antiAliased, r.rgb[0]].every((n) => Number.isSafeInteger(n) && n >= 0 && n <= total),
        );
        assert.equal(different + antiAliased, r.rgb[0], 'pixel count');
        assert(Array.isArray(v.menus) && Array.isArray(r.menuRows) && typeof r.tooltip === 'boolean');
        if (c.userTasks) assert(Array.isArray(v.taskExits), 'missing task exit observations');
        if (c.folder === 'debug-node') assert(Array.isArray(v.debug?.controls), 'missing debug controls');
        const fields = { ...differences(v, r), ...fixtureFields(c.id, e, r, rs[i - 1]) };
        if (c.pty) {
          assert(Number.isInteger(r.liveTerminals) && Array.isArray(r.scrollback));
          if (pane(v.tab) === 'terminal' && r.liveTerminals < 1) fields.liveTerminal = [true, false];
          if (c.id === 'steps/edge-scrollbar-terminal' && !r.scrollback.some((n) => n > 0))
            fields.scrollback = ['200 lines', r.scrollback];
        }
        Object.assign(shot, {
          fields,
          preconditions: preconditions(c, e),
          different,
          antiAliased,
          total,
          percent: Number(((100 * different) / total).toFixed(3)),
          hit: v.hit,
          tip: v.tip,
        });
        if (c.publisherInputs) assert.deepEqual(shot.preconditions, [], 'publisher reference did not reach intended state');
        if (c.locale) assert.deepEqual(shot.preconditions, [], 'reference language did not activate');
        if (plan.captureProductIcon) {
          assert.deepEqual(shot.preconditions, [], 'product icon theme failed to activate');
          assert(Number.isInteger(r.searchIcon), 'no RSCode product icon measurement');
        }
        if (c.id.startsWith('pixel/')) {
          if (scale === 2) {
            const { colors, nodes, radii } = read(dir + '/dom.json');
            assert(colors['--vscode-editor-background'] && nodes.length && radii.length, 'empty DOM');
            assert(radii.every((r) => nodes[r.index]?.box && r.borders.length === 4));
            item.dom = { colors: Object.keys(colors).length, nodes: nodes.length, radii: radii.length };
          }
          assert(v.theme.split(' ').includes('modern-ui'), 'VS layout changed');
          assert.equal(r.requestedTheme, c.settings['workbench.colorTheme']);
          assert.equal(r.themeApplied, true, 'offline theme not applied');
          assert.deepEqual(preconditions(c, e), [], 'invalid reference window');
          for (const key of ['quick', 'find', 'groups', 'panel', 'panelTab', 'tabs'])
            assert(!(key in fields), 'static transition failed: ' + key);
        }
      } catch (error) {
        item.errors.push(e.name + ': ' + error.message.slice(0, 320));
      }
    }
  } catch (error) {
    item.errors.push(error.message.slice(0, 400));
  }
  return item;
}

export function firstStateChange(c) {
  if (c.errors.length || c.requirements.length || c.missed?.length || c.unavailable?.length ||
      c.shots.some((s) => !s.fields || s.preconditions.length)) return;
  return c.shots.find((s) => Object.keys(s.fields).some((k) => k !== 'hoverMs'));
}

export function audit(root, probes = false, debug = false) {
  assert(!(debug && probes));
  const all = debug ? debugHits() : probes ? probeCases() : cases();
  assert.equal(new Set(all.map((c) => c.id)).size, debug ? 4 : probes ? 28 : 408);
  const results = all.map((c) => checkCase(c, root));
  const shots = results.flatMap((c) => c.shots),
    measured = shots.filter((s) => s.fields);
  const planned = results.reduce((n, c) => n + c.planned, 0);
  assert.equal(planned, debug ? 15 : probes ? 608 : 850);
  const limited = (c) => c.requirements.length || c.missed?.length || c.unavailable?.length;
  const ready = results
    .filter((c) => !limited(c) && !c.errors.length)
    .flatMap((c) => c.shots.filter((s) => s.fields && !s.preconditions.length));
  const fields = {};
  for (const s of measured) for (const k of Object.keys(s.fields)) fields[k] = (fields[k] || 0) + 1;
  let sequences = 0;
  const firstFields = {};
  if (!probes) for (const c of results) {
    if (c.id.startsWith('pixel/')) continue;
    const first = firstStateChange(c);
    if (!first) continue;
    first.firstChange = true;
    sequences++;
    for (const k of Object.keys(first.fields))
      if (k !== 'hoverMs') firstFields[k] = (firstFields[k] || 0) + 1;
  }
  const summary = {
    revision,
    scale,
    probes,
    dom: results.filter((c) => c.dom).length,
    cached: results.filter((c) => c.cached).length,
    planned,
    cases: results.length,
    measured: measured.length,
    excludedFrames: results.reduce((n, c) => n + (c.excluded ? c.planned : 0), 0),
    blockedFrames: results.reduce((n, c) => n + (c.blocked ? c.planned : 0), 0),
    withoutCaveats: ready.length,
    withoutCaveatsStateDifferences: ready.filter((s) => Object.keys(s.fields).length).length,
    excluded: results.filter((c) => c.excluded).length,
    blocked: results.filter((c) => c.blocked).length,
    errors: results.filter((c) => c.errors.length).length,
    unavailable: shots.filter((s) => s.unavailable).length,
    referenceOnly: shots.filter((s) => s.referenceOnly).length,
    windowCases: results.filter((c) => c.windowInputs).length,
    openRequests: results.reduce((sum, c) => sum + (c.windowInputs?.requests || 0), 0),
    requirements: results.filter(limited).length,
    preconditions: measured.filter((s) => s.preconditions.length).length,
    stateDifferences: measured.filter((s) => Object.keys(s.fields).length).length,
    timingOnly: measured.filter((s) => same(Object.keys(s.fields), ['hoverMs'])).length,
    pixelDifferences: measured.filter((s) => s.different > 0).length,
    fields,
    sequences,
    firstFields,
  };
  if (!summary.errors) {
    assert.equal(
      summary.measured + summary.excludedFrames + summary.blockedFrames + summary.unavailable,
      planned,
    );
    assert.equal(summary.measured, debug ? 15 : probes ? 608 : 755, 'paired frame inventory changed');
    if (!debug && !probes && scale === 2) assert.equal(summary.dom, 169);
  }
  return { summary, results };
}

if (import.meta.main) {
  const probes = process.argv.includes('--probes');
  const debug = process.argv.includes('--debug-hits');
  const root = path.resolve(process.env.PAIR_OUT || 'target/rokartur/' + (debug ? 'debug-hits' : probes ? 'reference' : 'runs'));
  mkdirSync(root, { recursive: true });
  const report = audit(root, probes, debug);
  writeFileSync(root + '/report.json', JSON.stringify(report, null, 2) + '\n');
  const { publish } = await import('./view.mjs');
  publish(root, report);
  const s = report.summary;
  console.log(s);
  if (
    s.errors ||
    !s.measured ||
    (process.argv.includes('--strict') &&
      (s.blocked ||
        s.unavailable ||
        s.requirements ||
        s.preconditions ||
        s.stateDifferences ||
        s.pixelDifferences))
  )
    process.exitCode = 1;
}
