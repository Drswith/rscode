import test from 'node:test';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import assert from 'node:assert/strict';
import { probes, leftPolicy } from './scenes.mjs';
import { compare, analyse, regions, reviewMenus, identicalHovers, menuCheck, firstDifferences, rankReport } from './report.mjs';

test('rank a control once at the first observable divergence, separate ownerless chains', () => {
  const event = (seq, issues, extra) => ({
    scene: 'editor', seq, key: 'editor/0', rect: [1, 2, 3, 4], phase: 'child', issues, ...extra,
  });
  const rows = [
    event(1, ['uncertain', 'pointer']),
    event(2, ['region'], { peer: { kind: '指针', seq: 8 } }),
    event(4, ['press'], { phase: 'press' }),
    event(5, ['popup'], { phase: 'release' }),
    event(6, [], { key: 'editor/1', menuCheck: { geometry: ['高度 +3px'] } }),
    event(7, ['excluded'], { key: 'editor/2', menuCheck: { geometry: ['高度 +3px'] } }),
    event(8, ['region'], { peer: { kind: '指针', seq: 2 } }),
    event(9, ['listWindow'], { rect: undefined, key: 'editor/event-9' }),
    event(10, ['listWindow'], { rect: undefined, key: 'editor/event-10' }),
  ];
  const rank = firstDifferences(rows);
  assert.deepEqual(rank.owners.map((g) => [g.signal, g.count]), [['menu.geometry', 1], ['press', 1]]);
  assert.deepEqual(rank.transitions.map((g) => [g.signal, g.count]), [['listWindow', 1]]);
  assert.match(rankReport(rank, { comparableOwners: 2, inclusiveIssues: 2 }), /index.html#editor-4/);
});

test('rendered menu checks match unique labels, states and relative order independently', () => {
  const item = (name, disabled = false, checked = false) => ({ name, disabled, checked });
  const expected = [item('Move...'), item('Hide', true), item('Pinned', false, 'true'),
    item('A'), item('A'), item('Ports'), item('Missing')];
  const actual = [item('Hide'), item('New'), item('Move…'), item('Pinned'), item('A', true)];
  assert.deepEqual(menuCheck(expected, actual), {
    matched: 3, disabled: ['Hide'], checked: ['Pinned'], order: ['Move...', 'Hide'],
    missing: ['Missing'], extra: ['New'], geometry: [],
  });
  assert.deepEqual(menuCheck([item('A'), item('B')], [item('A'), item('C'), item('B')]).order, []);
  assert.deepEqual(menuCheck([], [], [10, 10, 22, 24], [11, 5, 23, 26]).geometry, ['上边缘 -5px', '高度 +2px']);
});

test('compare full hover images, not just encoded length or tooltip presence', () => {
  const rows = ['New', 'Profiles', 'Kill', 'Other'].map((tip, seq) => ({
    seq,
    phase: 'dwell',
    vs: { tip },
    point: [seq, 0],
    rsImage: seq + '.png',
    issues: seq === 3 ? ['excluded'] : [],
  }));
  assert.equal(
    identicalHovers(rows, (name) => Buffer.from(name === '2.png' ? 'bb' : 'aa')),
    1,
  );
  assert.deepEqual(
    rows.map((r) => r.twin?.seq),
    [1, 0, undefined, undefined],
  );
});

test('compare the response partition inside a single row, excluding outside neighbours', () => {
  const rows = ['pointer', 'default', 'pointer'].map((cursor, seq) => ({
    key: 'view/1',
    seq,
    phase: 'child',
    rect: [2, 1, 20, 10],
    point: [1 + seq, 2],
    vs: { cursor },
    rs: { cursor: 'Default' },
    issues: [],
  }));
  regions(rows);
  assert.deepEqual(
    rows.map((r) => r.peer?.seq),
    [undefined, 2, 1],
  );
});

test('menu partition review keeps historic labels and rejects partial owners', () => {
  const sample = (key, seq, label, name) => ({
    key, seq, phase: 'context', rect: [0, 0, 20, 10], point: [seq, 2],
    vs: { menu: [['Copy']] }, rs: { menu: [label], menuRows: name ? [{ name }] : undefined }, issues: [],
  });
  const rows = [
    sample('a', 0, 'Tree', 'Copy'), sample('a', 1, 'Editor', 'Copy'),
    sample('b', 2, 'Copy', 'Copy'), sample('b', 3, 'Copy', 'Paste'),
    sample('c', 4, 'Tree', 'Copy'), sample('c', 5, 'Editor'),
    sample('d', 6, 'Copy', 'Copy'), sample('d', 7, 'Cut', 'Cut'),
  ];
  regions(rows);
  const before = rows.map((r) => r.peer?.seq);
  assert.deepEqual(reviewMenus(rows), {
    retained: 2, labelOnly: 2, rowOnly: 2, unverified: 2, reviewed: 6, skipped: 2,
  });
  assert.deepEqual(rows.map((r) => r.peer?.seq), before);
  assert.equal(rows[2].menuPeer.seq, 3);
  assert.deepEqual(rows[2].issues, []);
});

test('preserve adjacent hits, prefer a narrow child and clip at the viewport', () => {
  const parent = {
    rect: [0, 0, 22, 22],
    point: [11, 11],
    owner: 1,
    runs: [
      { axis: 'x', from: 0, end: 9, inside: true },
      { axis: 'x', from: 10, end: 21, inside: true },
      { axis: 'y', from: 0, end: 21, inside: true },
    ],
  };
  const child = { rect: [9, 9, 4, 4], point: [11, 11], owner: 2, runs: [] };
  const p = probes([parent, child], { dense: true });
  const points = new Map(p.map((e) => [e.point.join(), e]));
  assert.equal(p.length, points.size);
  assert.equal(points.get('11,11').owner, 2);
  for (const x of [9, 10]) assert.equal(points.get(x + ',11').type, 'seam');
  assert.ok(points.has('22,11') && points.has('11,22'));
  assert.ok(p.every((e) => e.point.every((i) => i >= 0)));
});

test('left clicks skip commands and disabled controls', () => {
  for (const kind of [
    'codicon-trash',
    'codicon-discard',
    'menuitem',
    'codicon-terminal-kill',
    'codicon-ellipsis',
  ])
    assert.equal(leftPolicy({ kind, name: 'Delete' }), null);
  assert.equal(leftPolicy({ kind: 'monaco-custom-toggle', disabled: true }), null);
  assert.equal(leftPolicy({ kind: 'codicon-ellipsis', name: 'More Actions...' }), 'popup');
  assert.equal(leftPolicy({ kind: 'codicon-case-sensitive' }), 'toggle');
});

test('an unregistered menu with a visual change is not counted as a silent right click', () => {
  const e = { phase: 'context', state: { menus: [{ items: [] }] } };
  assert.deepEqual(compare(e, { contextDelta: 0 }), ['menu']);
  assert.deepEqual(compare(e, { contextDelta: 105 }), ['overlay']);
  assert.deepEqual(compare(e, { contextDelta: 0 }, true), ['uncertain']);
  assert.deepEqual(compare(e, { menu: [3, 2, 1, 1], items: [] }), []);
});

test('a missing frame fails, a different starting view suppresses follow-up claims', () => {
  const p = {
    scene: 'editor',
    meta: {},
    inventory: { targets: [], blocked: [] },
    events: [
      { seq: 1, phase: 'base', state: { side: 'Explorer', menus: [] } },
      { seq: 2, phase: 'context', state: { menus: [{ items: [] }] } },
    ],
  };
  const rs = [
    { seq: 1, side: 'Search' },
    { seq: 2, contextDelta: 0 },
  ];
  assert.throws(() => analyse(p, rs.slice(0, 1)), /missing frame/);
  assert.throws(() => analyse(p, [rs[0], { seq: 2, image: 'unpaired.png' }]), /missing image pair/);
  const result = analyse(p, rs);
  assert.ok(result.stats.drift);
  assert.deepEqual(result.rows[1].issues, ['uncertain']);
});

test('compare the same VS Code trace, separating newly observable owners from regressions', (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'interaction-compare-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const write = (name, issues) => {
    fs.mkdirSync(path.join(root, name, 'view'), { recursive: true });
    const put = (file, value) =>
      fs.writeFileSync(path.join(root, name, file + '.json'), JSON.stringify(value));
    put('view/baseline', { scene: 'view', events: [0, 1, 2].map((seq) => ({
      seq, phase: 'context', state: { menus: [{ rect: [0, 0, 100, 50] }] },
    })) });
    put('view/replay', [
      { seq: 0, menu: name === 'before' ? null : [0, 0, 130, 50] },
      { seq: 1, menu: [0, 0, name === 'before' ? 102 : 101, 50] },
      { seq: 2, menu: [25, 0, 100, 50] },
    ]);
    put(
      'events',
      issues.map((tags, seq) => ({
        scene: 'view',
        phase: 'context',
        seq,
        key: 'view/' + seq,
        rect: [0, 0, 1, 1],
        image: 'vs.png',
        rgb: name === 'before' ? [102400, 307200] : [51200, 153600],
        menuCheck: name === 'after' && seq === 0
          ? menuCheck([{ name: 'A', disabled: false }], [{ name: 'A', disabled: true }])
          : seq === 1 ? menuCheck([{ name: 'B' }], [{ name: 'B', checked: name === 'before' }]) : undefined,
        issues: tags,
      })),
    );
    put('summary', {
      errors: [],
      scenes: [{ scene: 'view' }],
      counts: {
        points: 3,
        plannedPoints: 3,
        samples: 3,
        comparableOwners: name === 'before' ? 2 : 3,
        issues: name === 'before' ? 1 : 2,
        inclusiveIssues: name === 'before' ? 2 : 3,
      },
    });
  };
  write('before', [['menu'], [], ['uncertain']]);
  write('after', [[], ['tip'], ['menu']]);
  const compare = () =>
    spawnSync(process.execPath, [path.join(import.meta.dirname, 'compare.mjs'), 'before', 'after'], {
      cwd: root,
      encoding: 'utf8',
    });
  const run = compare();
  assert.equal(run.status, 0, run.stderr);
  assert.ok(run.stdout.includes('|合计|2|1|1|1|1|'));
  assert.ok(run.stdout.includes('|全部可比截图|2|10.000% → 5.000%|0.1000 → 0.0500|'));
  assert.ok(run.stdout.includes('|任一项|1|0|1|0||'));
  assert.ok(run.stdout.includes('|菜单可用状态不同|1|1|'));
  assert.ok(run.stdout.includes('两个口径合并去重后有 2 个'));
  assert.ok(run.stdout.includes('|菜单勾选不同|1|0|1|0|'));
  assert.ok(run.stdout.includes('去重后 2 → 2，消失 0，新增 0'));
  assert.ok(run.stdout.includes('另有 1 次新获得、0 次失去菜单行记录'));
  assert.ok(run.stdout.includes('view 共 1 个，其中 1 个有报警'));
  fs.writeFileSync(path.join(root, 'after/view/baseline.json'), '{}');
  assert.match(compare().stderr, /different VS Code trace/);
});

test('state totals require every transition and separate exclusions from mismatches', () => {
  const plan = {
    scene: 'stateScroll',
    meta: {},
    inventory: { targets: [], blocked: [] },
    reached: [{ seq: 1 }, { seq: 2 }, { seq: 3 }],
    events: [1, 2, 3].map((seq) => ({
      seq, phase: 'scroll', point: [50, 50], key: seq === 3 ? 'Ports' : undefined,
      state: { menus: [], scrollY: 50 },
    })),
  };
  const frames = plan.events.map(({ seq }) => ({ seq, scrollY: seq === 1 ? 50 : 0 }));
  const { stats } = analyse(plan, frames);
  assert.deepEqual([stats.stateSteps, stats.stateComparable, stats.stateDifferences], [3, 2, 1]);
  plan.reached.push({ seq: 4 });
  assert.throws(() => analyse(plan, frames), /missing state transitions/);
});

test('state probes compare observed results independently of injected inputs', () => {
  const state = { scrollY: 50, selectedText: true, hasAdded: false, focused: false, menus: [],
    quick: false, sidebarWidth: 300, groups: 2 };
  const r = { ...state, menu: null };
  assert.deepEqual(compare({ phase: 'scroll', state }, r, false), []);
  assert.deepEqual(compare({ phase: 'blur', state }, { ...r, menu: [0, 0, 20, 20] }, false), ['focus']);
  assert.deepEqual(compare({ phase: 'drag', state }, {
    ...r, scrollY: 180, selectedText: false, hasAdded: true, groups: 1, sidebarWidth: null,
  }, false), ['scroll', 'selection', 'files', 'arrangement']);
  assert.deepEqual(compare({ phase: 'drag', state }, { ...r, sidebarWidth: 301 }, false), []);
  assert.deepEqual(compare({ phase: 'drag', state }, { ...r, sidebarWidth: null }, false), ['arrangement']);
  const switched = { ...state, panelSwitch: 'Output', tab: 'Output', tabs: [], panel: [352, 477, 924, 291] };
  assert.deepEqual(compare({ phase: 'release', state: switched },
    { ...switched, panel: [352, 486, 924, 282] }, false), ['layout']);
});

test('overlay clicks exclude arbitrary commands, including right-click acceptance', async () => {
  const { actions } = await import('./overlays.mjs');
  const option = (name) => ({ role: 'option', name, kind: 'monaco-list-row' });
  assert.equal(actions('palette', option('Delete File')), 'hover');
  assert.equal(actions('quickOpen', option('app.ts src, recently opened')), 'last');
  const menu = { role: 'menuitem', kind: 'action-menu-item', name: 'Delete' };
  assert.equal(actions('treeMenu', menu), undefined);
  assert.equal(actions('tabsMenu', { ...menu, disabled: true }), 'menu');
  assert.equal(actions('keys', { role:'button', kind:'action-label.codicon.codicon-keybindings-edit' }), 'dialog');
});

test('paired press requires its own before frame and release on the same owner', async () => {
  const { checkOverlayEvents } = await import('./overlays.mjs');
  const t = { role: 'button', name: 'Maximize Secondary Side Bar',
    kind: 'action-label.codicon.codicon-auxiliarybar-maximize', owner: 2 };
  const events = ['context','ready','press','release'].map((phase) =>
    ({ phase, key: 'auxiliary/2', image: phase + '.png' }));
  const check = () => checkOverlayEvents(events, [t], 'auxiliary');
  assert.throws(check, /incomplete click/);
  events[2].pressDelta = [0,0];
  const box = { ...t, point:[1,1], rect:[0,0,2,2], runs:[] };
  assert.throws(() => checkOverlayEvents(events, [box], 'auxiliary', {}), /lost position/);
  assert.equal(check(), 1);
  events[3].key = 'auxiliary/3';
  assert.throws(check, /incomplete click/);
  events[3].key = 'auxiliary/2';
  events.shift();
  assert.throws(check, /missing right click/);
});

test('a lost modal suppresses subsequent clicks until an independently verified reentry', () => {
  const state = { menus: [], preferences: true, recorder: false, maximized: false, tabs: [] };
  const plan = { scene: 'testDialog', meta: {}, inventory: { targets: [], blocked: [] },
    events: ['base','ready','press','release','ready','press','release'].map((phase,seq) =>
      ({ seq, phase, owner: 1, point:[2,3], image:'vs.png', state })) };
  const replay = plan.events.map(({ seq }) => ({ ...state, seq, image:'rs.png', modal: true,
    preferences: seq === 0 || seq >= 4, pressDelta:[5,0] }));
  const { rows } = analyse(plan, replay);
  assert.deepEqual(rows[2].issues, ['uncertain']);
  assert.deepEqual(rows[3].issues, ['uncertain']);
  assert.deepEqual(rows[5].issues, ['press']);
  assert.deepEqual(rows[6].issues, []);
});

test('visible selection, active file, and press changes are distinct from pointer landing', () => {
  const state = { menus: [], tabs: [], preferences: true, shortcutTitle: 'Copy',
    scopeTab: 'User', recorder: true, maximized: false };
  const release = { phase:'release', state };
  assert.deepEqual(compare(release, { ...state, shortcutTitle:'Paste',scopeTab:'Workspace',recorder:false }),
    ['shortcutTitle','scopeTab','recorder']);
  assert.deepEqual(compare({ phase:'context',state:{menus:[],activeFile:'lib.rs',quick:false} },
    {activeFile:'app.ts',quick:true}), ['popup','navigation']);
  assert.deepEqual(compare({ phase:'context',state:{ ...state,formatOnSave:true} },
    {formatOnSave:false}), ['formatOnSave']);
  assert.deepEqual(compare({phase:'press',state}, {delta:[100,0],pressDelta:[0,0]}), []);
});

test('terminal split button uses the innermost adjacent hit pixels and requires both presses', async () => {
  const { seam, checkPanelClicks } = await import('./panel.mjs');
  const targets = ['New Terminal', 'Launch Profile...'].map((name, owner) => ({
    role: 'button', name, owner, runs: [
      { axis: 'x', inside: false, from: 0, end: 90 },
      { axis: 'x', inside: true, from: owner ? 19 : 0, end: owner ? 34 : 18 },
    ],
  }));
  const scene = 'terminalToolbar';
  const ready = seam(targets).map(([t, x]) => ({ key: scene + '/' + t.owner, point: [x, 43] }));
  assert.deepEqual(ready.map((r) => r.point[0]), [19, 18]);
  checkPanelClicks(scene, targets, ready);
  assert.throws(() => checkPanelClicks(scene, targets, [ready[0], ready[0]]), /missing seam/);
  targets[1].runs[1].from++;
  assert.throws(() => seam(targets), /split-button/);
});

test('opening a picker checks both stale opener hints and missing input hints', () => {
  const state = { menus: [], tabs: [], quick: true, tip: '' };
  for (const phase of ['entry', 'release']) {
    const event = { phase, state };
    const replay = { ...state, tooltip: true };
    assert.deepEqual(compare(event, replay), ['extraTip']);
    assert.deepEqual(compare(event, { ...replay, tooltip: false }), []);
    assert.deepEqual(compare({ phase, state: { ...state, tip: 'Search files' } },
      { ...replay, tooltip: false }), ['tip']);
    assert.deepEqual(compare(event, replay, true), ['uncertain']);
  }
});

test('a visible picker or two terminals alone do not establish the same result', () => {
  const state = { menus: [], tabs: [], quick: true, pickerRows: ['LF', 'CRLF'] };
  const event = { phase: 'release', state };
  assert.deepEqual(compare(event, { ...state, pickerRows: ['CRLF', 'LF'] }), ['pickerRows']);
  const terminal = { ...state, quick: false, pickerRows: undefined, terminalsCount: 2,
    terminalSelection: 0, panes: 2 };
  assert.deepEqual(compare({ ...event, state: terminal }, { ...terminal, terminalSelection: 1, panes: 1 }),
    ['terminalSelection', 'panes']);
  assert.deepEqual(compare({ ...event, state: terminal }, { ...terminal, terminalSelection: 1 }, true),
    ['uncertain']);
});

test('navigation requires both inner edges and the original click per tab', async () => {
  const { checkOverlayEvents } = await import('./overlays.mjs');
  const targets = [{ role: 'tab', owner: 2, name: 'Search', point: [26, 101], rect: [8, 83, 36, 36] }];
  const hit = (phase,x) => ({ phase, point: [x,101], key: 'activitySwitch/2', image: phase + '.png' });
  const events = [11,40,26].flatMap((x) => [hit('dwell', x), hit('context', x)]);
  events.push(hit('ready',26), {...hit('press',26),pressDelta:[11,7]}, hit('release',26));
  assert.equal(checkOverlayEvents(events, targets, 'activitySwitch', {}), 1);
  events.splice(3,1);
  assert.throws(() => checkOverlayEvents(events, targets, 'activitySwitch', {}), /navigation context/);
});

test('navigation keeps both preview hits, avoids unrelated rows and only probes supported menus', async () => {
  const { navigationPath, navigationPoints } = await import('./scenes.mjs');
  const file = { role: 'treeitem', name: 'lib.rs', point: [170,68], rect:[16,57,310,22] };
  const targets = [file, { ...file, name: 'src', point:[170,46] },
    { kind:'monaco-icon-label', iconWidth:16, rect:[46,57,100,22] }].map((t)=>({kind:'',...t}));
  const rows = navigationPath('fileOpen',targets);
  assert.deepEqual(rows.map(({p})=>p), [[54,68],[170,68]]);
  assert.deepEqual(navigationPoints('panelSwitch',{name:'Ports'},[35,45]),[[35,45]]);
});

test('panel traversal covers the whole leading inset and identifies the contextual hide action', async () => {
  const { navigationPoints } = await import('./scenes.mjs');
  const { tabMenuTarget } = await import('./report.mjs');
  const t = { name: 'Output', rect: [442,478,75,32], runs: [
    {axis:'x',inside:true,from:442,end:456,hit:'action-item'},
    {axis:'x',inside:true,from:457,end:500,hit:'action-label'},
  ] };
  assert.deepEqual(navigationPoints('panelSwitch', t, [479,494]).map(([x])=>x),
    [...Array.from({length:15}, (_,i)=>442+i), 513, 479]);
  assert.equal(tabMenuTarget([{name:'Output'}, {name:"Hide 'Problems'"}]), 'Problems');
  assert.equal(tabMenuTarget([{name:'Hide Badge'}]), undefined);
});

test('missing control, false value and a click changing a neighbouring section are distinct', async () => {
  const { controlChanges } = await import('./report.mjs');
  const vs = { installed: true, popular: true, recommended: false };
  const rs = { installed: true, popular: true };
  assert.deepEqual(controlChanges(undefined, vs, rs), { changed: [], missing: ['recommended'] });
  assert.deepEqual(controlChanges([vs, rs], vs, rs).changed, []);
  assert.deepEqual(controlChanges([vs, rs], { ...vs, popular: false }, { ...rs, installed: false }).changed,
    ['installed', 'popular']);
  assert.deepEqual(controlChanges([vs, rs], { ...vs, matches: 3 }, { ...rs, matches: 0 }).changed, ['matches']);
});

test('reject a repeated centre hit, a lost filter and release over a launch action', async () => {
  const { checkPanelClicks } = await import('./panel.mjs');
  const hits = (n) => Array(n).fill({ image: 'vs.png', phase: 'ready' });
  const target = { kind: 'monaco-list-row', role: 'treeitem', owner: 1, name: 'greet at column 3' };
  const repeated = Array(3).fill({ key: 'results/1', phase: 'release', point: [100, 55],
    observed: [{ controls: { selection: 'Ln 2, Col 8 (5 selected)' }}], image: 'click.png' });
  assert.throws(() => checkPanelClicks('results', [target], hits(12), repeated), /missing result region/);
  assert.throws(() => checkPanelClicks('replace', [], hits(16), []), /missing typed value/);
  const button = { ...target, kind: 'monaco-text-button' };
  assert.throws(() => checkPanelClicks('debug', [button], hits(3),
    ['release', 'cancel'].map(phase => ({ key: 'debug/1', phase, image: 'x' }))), /drag-off/);
});

test('a complete click trace without corresponding disclosure state cannot pass', async () => {
  const { checkPanelClicks } = await import('./panel.mjs');
  const controls = { 'Installed Section': true, 'Popular Section': false };
  const ready = Array(6).fill({ key: 'extensions/29', issues: [], observed: [{ controls }, { controls }] });
  checkPanelClicks('extensions', [], ready, []);
  ready[1] = { ...ready[1], observed: [{ controls }, { controls: { 'Installed Section': true } }] };
  assert.throws(() => checkPanelClicks('extensions', [], ready, []), /unsampled control/);
});

test('menu traversal samples gutters, row boundaries and verifies the actual parent', async () => {
  const {menuPoints, checkMenu, compareMenu} = await import('./menu.mjs');
  const button = {owner: 3, role:'menuitem', kind:'action-menu-item', rect:[10,50,100,22], point:[60,61],
    runs: [{axis:'x', inside:true, from:23, end:37}, {axis:'x', inside:true, from:82, end:98}]};
  assert.deepEqual(menuPoints(button), [[10,61],[109,61],[60,49],[60,50],[60,71],[60,72],[30,61],[90,61]]);
  assert.throws(() => checkMenu('manage', [button], [{phase:'base', vs:{menu:[['Themes']]}}]), /missing menu hit/);
  const sample = {state:{menuPath:['Themes…', 'Color Theme']}};
  const child = {parent:3};
  const right = {menuPath:['Themes...', 'Color Theme'], submenuParent:'Themes'};
  assert.equal(compareMenu(sample, right, child), undefined);
  assert.equal(compareMenu(sample, {...right, submenuParent:'Profiles'}, child), 'uncertain');
  assert.equal(compareMenu(sample, {...right, menuPath:['Themes']}, child), 'uncertain');
  assert.equal(compareMenu(sample, {...right, menuPath:['Themes']}, button), 'menuDepth');
  assert.equal(compareMenu(sample, {...right, menuPath:['Themes','Icons']}, child), 'menuFocus');
});

test('scroll coverage requires real wheel inputs, return to top and every reference file', async () => {
  const {listDifference, listShift, listSize, checkListEvents} = await import('./states.mjs');
  assert.equal(listShift([['a',40],['b',62],['c',84]], [['b',12],['c',34],['d',56]]),50);
  assert.equal(listShift([['a',40]], [['b',40]]),null);
  const clip = [48,95,298,616];
  assert.equal(listDifference([['b',117]], [['a',95],['b',117]], clip), 'listEdge');
  assert.equal(listDifference([['b',117]], [['a',99],['b',117]], clip), 'listWindow');
  assert.equal(listDifference([['b',117]], [['a',95],['c',117]], clip), 'listWindow');
  const files = Array.from({length:listSize}, (_,i) => ['probe-row-' + String(i).padStart(3,'0') + '.txt',i*22]);
  function frame(phase, listRows, sign) {
    return {phase, image:'both', listClip: [0,0,300,500], issues:[], observed:[{listRows}, {listRows:listRows.slice(0,2)}],
      wheel: {wheelDeltaY:-120*sign,overList:true}, logicalScroll:50*sign, listShift:[50*sign,0]};
  }
  const probe = (seq) => [10,60].map((x,i) => ({key:'row', image:'both', point:[x,100], phase:'dwell',seq:seq+i}));
  const rows = [frame('base',files.slice(0,3)),frame('scroll',files.slice(1),1), ...probe(2), ...probe(4),
    {...frame('scroll',files.slice(0,3),-1),seq:6},...probe(7), {phase:'release'}];
  const check = () => checkListEvents('stateQuickRows',rows);
  assert.deepEqual(check().visited,[120,3]);
  rows[1].wheel.overList = false;
  assert.throws(check, /wheel missed/);
  rows[1].wheel.overList = true;
  rows[1].observed[0].listRows.pop();
  assert.throws(check, /missed reference row 119/);
});

test('independent submenu pass preserves outside neighbours when row width changes', async () => {
  const {project} = await import('./menu-relative.mjs');
  const move = (x,y) => project([x,y], [10,36,181,24], [30,51,101,24]);
  assert.deepEqual(move(10,36),[30,51]);
  assert.deepEqual(move(190,59),[130,74]);
  assert.deepEqual(move(100,35),[80,50]);
  assert.deepEqual(move(100,60),[80,75]);
});
