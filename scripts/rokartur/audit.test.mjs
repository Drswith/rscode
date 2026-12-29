import assert from 'node:assert/strict';
import test from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { cases, debugHits } from './catalog.mjs';
import { themes, isolateFixtureGit } from './cases.mjs';
import { identity, makePlan, verifyPtyPlan } from './protocol.mjs';
import { probeCases, pointFor, verifyTarget } from './probes.mjs';
import { referenceKey, restore, storeReference } from './cache.mjs';
import { setup, write } from './fixture.mjs';
import { audit, differences, fixtureFields, firstStateChange, preconditions, startupViewport, windowInputs } from './report.mjs';
import { verify } from './corner-check.mjs';

isolateFixtureGit(process.env);
const all = cases();
function temporary(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'rscode-pair-test-'));
  t.after(() => fs.rmSync(dir, { force: true, recursive: true }));
  return dir;
}

test('window observations account for every main key, release and wait exactly once', () => {
  const events = ['key', 'wait', 'up', 'key'].map((op, seq) => ({ op, seq }));
  events[3].window = 'auxiliary';
  const rows = events.slice(0, 3).map(({ seq }) => ({ seq, openRequests: Number(seq === 1) }));
  assert.deepEqual(windowInputs(events, rows), { samples: 3, requests: 1 });
  assert.throws(() => windowInputs(events, rows.slice(1)));
  assert.throws(() => windowInputs(events, [...rows, rows[0]]));
  rows[0].openRequests = -1;
  assert.throws(() => windowInputs(events, rows));
});

test('visible panels and restored windows require measured launch sizes', () => {
  assert.equal(startupViewport({}), null);
  assert.throws(() => startupViewport({ events: [{ state: { panel: [52, 440, 968, 300] } }] }));
  assert.throws(() => startupViewport({ op: 'restart' }));
  assert.deepEqual(startupViewport({ startupViewport: [1440, 897] }), [1440, 897]);
  assert.throws(() => startupViewport({ initialSize: [1440, 897] }), /unexpected replay launch size/);
  for (const size of [[0, 2], ['1440', 897], [1440], null])
    assert.throws(() => startupViewport({ startupViewport: size }));
});

test('all upstream actions, optional combinations and named shots remain accounted for', () => {
  assert.equal(all.length, 408);
  assert.equal(new Set(all.map((c) => c.id)).size, 408);
  assert.equal(all.filter((c) => c.id.startsWith('ui-pair/')).length, 142);
  const pixels = all.filter((c) => c.id.startsWith('pixel/'));
  assert.equal(pixels.length, 169);
  for (const theme of Object.keys(themes))
    assert.equal(pixels.filter((c) => c.id.endsWith('/' + theme)).length, 13);
  const events = all.flatMap(makePlan).flatMap((p) => p.events);
  assert.equal(events.length, 6169);
  assert.equal(events.filter((e) => e.phase === 'shot').length, 850);
  assert.equal(all.filter((c) => c.excluded && !c.blocked).length, 22);
  assert.deepEqual(
    all.filter((c) => c.blocked).map((c) => c.id),
    [],
  );
  assert.equal(all.filter((c) => !c.excluded).flatMap((c) => c.steps.filter((s) => s.shot)).length, 767);
  assert.throws(() => makePlan({ steps: [{ mystery: true }] }), /unsupported/);
});

test('no omitted startup files, escaped paths or unknown fixture directories', (t) => {
  const tmp = temporary(t);
  assert.throws(() => write(tmp, '../escape', ''), /unsafe/);
  for (const c of all.filter((c) => !c.excluded && !c.id.startsWith('steps/'))) {
    const dir = path.join(tmp, c.id);
    const ws = setup(dir, c, 'vs');
    for (const file of c.paths) assert(fs.existsSync(path.join(ws, file)), c.id + ': ' + file);
  }
});

test('replay identity invalidates changed inputs and an empty run cannot pass', (t) => {
  const c = all[0],
    p = makePlan(c),
    key = identity(c, p);
  for (const change of [{ settings: { 'workbench.colorTheme': 'Red' } }, { folder: 'other' }, { git: true }])
    assert.notEqual(identity({ ...c, ...change }, p), key);
  assert.notEqual(identity(c, { ...p, events: p.events.slice(1) }), key);
  const { summary } = audit(temporary(t));
  assert.equal(summary.errors, 408);
  assert.equal(summary.measured, 0);
});

test('blank area, menu flags, panel geometry and different hovers remain distinct', () => {
  const v = {
    side: 'RUN AND DEBUG',
    groups: 1,
    tabs: ['a'],
    menus: [{ rect: [2, 3, 4, 5], items: [{ name: 'Cut', disabled: true }] }],
    tip: 'Tooltip',
    cursor: 'pointer',
    panel: [10, 20, 30, 40],
    tab: 'Terminal',
    modal: [],
  };
  const r = {
    side: 'Debug',
    groups: 1,
    tabs: ['a'],
    menu: [2, 3, 4, 5],
    menuRows: [{ name: 'Cut', disabled: false }],
    tooltip: false,
    cursor: 'Default',
    panel: [10, 22, 30, 40],
    tab: 'Terminal',
  };
  const result = differences(v, r);
  assert.deepEqual(Object.keys(result).sort(), ['cursor', 'menu.disabled', 'panelRect', 'tooltip']);
  assert.deepEqual(differences(v, { ...r, menu: null }).menu, [1, 0]);
  const problems = { ...v, tab: 'Problems 1' };
  const panel = { ...r, tab: 'Problems', labels: [['Problems', [11, 27]], ['1', [32, 27]]] };
  assert.deepEqual(differences(problems, panel), result);
  panel.labels[1][1][1] += 40;
  assert.deepEqual(differences(problems, panel).problemsBadge, ['1', null]);
  v.menuDetails = [{entries: [{label: 'Cut', shortcut: '⌘X', focused: true}, {separator: true}]}];
  r.menuEntries = [{label:'Cut', submenu: true}];
  v.tip = 'Explorer (⇧⌘E)';
  r.tooltip = true;
  r.labels = [['Explorer', [20, 50, 32, 16]], [' (⇧⌘E)', [52, 50, 40, 16]]];
  const detail = differences(v, r);
  assert.deepEqual(detail['menu.focus'], ['Cut', null]);
  assert.deepEqual(detail['menu.shortcut'], [['Cut','⌘X',null]]);
  assert.deepEqual(detail['menu.separators'], [[1],[]]);
  assert.deepEqual(detail['menu.submenu'], [['Cut',null,true]]);
  assert(!detail.hoverLabel);
  r.labels[1][1][1] += 20;
  assert(differences(v,r).hoverLabel);
  const e = { name: 'graph-collapsed', state: { rows: [{ text: 'Graph', expanded: 'true' }] } };
  assert.equal(preconditions({ id: 'ui-pair/m11/scm-panes' }, e).length, 1);
  e.state.rows[0].expanded = 'false';
  assert.equal(preconditions({ id: 'ui-pair/m11/scm-panes' }, e).length, 0);
});

test('only the first non-timing change of a fully comparable sequence is flagged', () => {
  const shots = [{}, { hoverMs: [525, 500] }, { menu: [1, 0] }, { tabs: [[], ['a']] }]
    .map((fields) => ({fields, preconditions: []}));
  const c = { errors: [], requirements: [], shots };
  assert.equal(firstStateChange(c), shots[2]);
  for (const reason of ['requirements', 'unavailable', 'missed', 'errors'])
    assert.equal(firstStateChange({ ...c, [reason]: ['blocked'] }), undefined);
  shots[0].preconditions.push('no provider');
  assert.equal(firstStateChange(c), undefined);
});

test('all four themes reach each distinct target and recorded menu hit', (t) => {
  const plans = probeCases().map(makePlan);
  assert.equal(plans.length, 28);
  assert.equal(plans.flatMap((p) => p.events).length, 1940);
  assert.equal(plans.flatMap((p) => p.events.filter((e) => e.phase === 'shot')).length, 608);
  assert.equal(audit(temporary(t), true).summary.errors, 28);
  for (const p of plans) {
    for (const name of Object.keys(p.targets))
      assert.equal(p.events.filter((e) => ['move','right'].includes(e.op) && e.point === name).length, 1);
  }
  const box = [15, 25, 200, 22];
  assert.deepEqual(pointFor(box, { empty: true }), [55,77]);
  assert.deepEqual(pointFor(box, { edge: 'right' }), [211,36]);
  assert.throws(() => pointFor([0, 0, 0, 8], {}));
  assert.throws(() => pointFor([1023, 0, 12, 8], {}));
  const previous = { state: { menuDetails: [{ entries: [
    { separator: true }, {disabled:true}, {action:{box}},
  ] }] } };
  const event = { op:'move', point:[35,36], targetName:'first-enabled', targetBox:box };
  const check = () => verifyTarget({}, {point:'first-enabled'}, event, previous);
  check();
  event.point[0]++;
  assert.throws(check);
});

test('theme breakdown counts a timed hover separately from state changes', async () => {
  const {probeBreakdown} = await import('./summary.mjs');
  const [dark, light] = probeBreakdown([{ id:'probe/hover/title/dark', shots:[
    { name:'back-shown', percent:1, fields:{ hoverMs: [1525,1500] } },
    { name:'back-leaving', percent:4, fields:{ tooltip:[true,false] } },
  ]}]);
  assert.deepEqual(dark,['dark',2,1,1,0,'2.500%']);
  assert.deepEqual(light,['light',0,0,0,0,'—']);
});

test('only the pinned terminal traces can run live, including a cold replay', () => {
  const live = all.filter((c) => c.pty);
  assert.equal(live.length, 25);
  assert.deepEqual(live.filter((c) => c.userTasks).map((c) => c.id).sort(),
    ['ui-pair/m11/task-presentation', 'ui-pair/m11/user-tasks', 'ui-pair/m11/user-tasks-rerun']);
  assert.equal(live.filter((c) => c.window === 'panel').length, 13);
  for (const id of ['ui-pair/corners/workbench', 'ui-pair/m33/panel', 'steps/layout-positions'])
    assert(live.some((c) => c.id === id));
  for (const c of live) {
    const plan = makePlan(c);
    verifyPtyPlan(c,plan);
    const restart = plan.events.find((e) => e.op === 'restart');
    if (restart) restart.startupViewport = [1280, 800];
    verifyPtyPlan(c,JSON.parse(JSON.stringify(plan)));
    plan.events.at(-1).key = 'different';
    assert.throws(() => verifyPtyPlan(c,plan));
  }
});

test('a reused task terminal needs a second completed command and a new replay result', () => {
  const c = all.find((c) => c.id === 'ui-pair/m11/user-tasks-rerun');
  const command = '0 echo user task in workspace';
  const e = { name: 'user-task-reran', state: { tab: 'Terminal', terminals: 1, taskExits: [command] } };
  assert(preconditions(c, e).length);
  e.state.taskExits.push(command);
  assert.deepEqual(preconditions(c, e), []);
  const task = { revision: 2, label: 'hello from the profile', exit: 'Succeeded (exit 0)' };
  const r = { task, labels: [] };
  assert.deepEqual(fixtureFields(c.id, e, r, r), { taskReran: [true, false] });
  assert.deepEqual(fixtureFields(c.id, e, r, {task: {revision: 1}}), {});
  const p = all.find((c) => c.id === 'ui-pair/m11/task-presentation');
  e.name = 'quiet-fail-ran';
  e.state.taskExits = ['0 echo quiet pass', '0 echo closing', '0 echo quiet fail; exit 3'];
  assert(preconditions(p, e).length);
  e.state.taskExits[2] = '3 echo quiet fail; exit 3';
  assert.deepEqual(preconditions(p, e), []);
  e.state.terminals = 0;
  assert(preconditions(p, e).length);
});

test('debug hit corrections keep all original shots and leave pinned inputs intact', (t) => {
  const original = JSON.stringify(all);
  for (const c of debugHits()) {
    const fixed = all.find((source) => source.source === c.source);
    const shots = (spec) => spec.steps.map((s) => s.shot).filter(Boolean);
    assert.deepEqual(shots(c), shots(fixed));
    assert.deepEqual(c.paths, fixed.paths);
    const moves = makePlan(c).events.filter((e) => ['move','click','double','right'].includes(e.op));
    assert.deepEqual(moves.map((e) => e.point), Object.keys(c.targets));
  }
  assert.equal(JSON.stringify(cases()), original);
  assert.equal(audit(temporary(t), false, true).summary.errors, 4);
});

test('debug traces require the paused source line and the requested interaction target', () => {
  const c = all.find((c) => c.id === 'ui-pair/debug/call-stack-menu');
  const controls = ['Continue', 'Step Over', 'Step Into', 'Step Out', 'Restart', 'Stop'].map((s) => s + ' (key)');
  const debug = { file: 'app.js', line: 5, controls };
  const e = { name: 'stopped', state: { debug, menus: [] } };
  assert.deepEqual(preconditions(c, e), []);
  const r = { labels: [], debug: { status: 'Starting', location: null } };
  assert.deepEqual(fixtureFields(c.id,e,r), {
    debugStatus: ['Stopped','Starting'], pausedSource: ['app.js',null], pausedLine: [5,null],
  });
  debug.line = 6;
  assert(preconditions(c, e).length);
  debug.line = 5;
  e.name = 'frame-menu';
  e.state.menus = [{ items: [{ name: "Hide 'Call Stack'" }] }];
  assert.deepEqual(preconditions(c, e), ['stack frame context menu']);
  e.state.menus[0].items = [{name: 'Copy Call Stack'}];
  assert.deepEqual(preconditions(c, e), []);
  controls.pop();
  assert(preconditions(c, e).length);
});

test('reference cache follows steps, environment and build and never restores CPU frames', (t) => {
  const c = all.find((c) => c.id === 'pixel/file/dark');
  const key = (c, build) => referenceKey(c, identity(c,makePlan(c)), build);
  assert.equal(key(all.find((x) => x.id.endsWith('/m12/timeline')), 'build'),null);
  assert.notEqual(key(c,'a'), key(c,'b'));
  assert.notEqual(key(c,'a'), key({...c,settings:{}},'a'));
  const entry = path.join(temporary(t),key(c,'a'));
  const out = temporary(t), dest = temporary(t);
  for (const f of ['baseline.json','dom.json','vs-1.png','rs-1.png','result.json']) write(out,f,'first');
  assert(!restore(entry,dest));
  storeReference(entry,out);
  assert(restore(entry,dest));
  assert.deepEqual(fs.readdirSync(dest).sort(),['baseline.json','dom.json','vs-1.png']);
  write(entry,'vs-1.png','corrupt');
  assert(!restore(entry,dest));
  write(out,'vs-1.png','fresh');
  storeReference(entry,out);
  assert(restore(entry,dest));
  assert.equal(fs.readFileSync(path.join(dest,'vs-1.png'),'utf8'),'fresh');
});

test('the menu fixture preserves declarative contributions on both engines without JS', (t) => {
  const menus = all.filter((c) => c.menus);
  assert.equal(menus.length, 11);
  for (const side of ['vs', 'rs']) {
    const root = temporary(t);
    setup(root,menus.find((c) => c.id.endsWith('/title-bar')),side);
    const dir = path.join(root,'extensions/port.menus-0.0.1',side === 'rs' ? 'extension' : '');
    assert.deepEqual(fs.readdirSync(dir), ['package.json']);
    const pkg = JSON.parse(fs.readFileSync(path.join(dir,'package.json')));
    assert.equal(Object.keys(pkg.contributes.menus).length, 9);
    assert(!pkg.main && !pkg.activationEvents);
  }
});

test('corner lab rejects missing or new failing cases even if previous gaps improve', () => {
  const group = () => ({
    total: 33,
    passed: 33,
    cases: Array.from({ length: 33 }, (_, i) => ({ name: 'case ' + i, passed: true })),
  });
  const report = {
    pinnedLive: group(),
    pinnedCpu: group(),
    liveCpu: group(),
    thresholds: { max: 4, backdrop: 9, backdropInside: 1 },
  };
  assert.deepEqual(verify(report), []);
  report.liveCpu.cases[0].passed = false;
  report.liveCpu.passed--;
  assert.throws(() => verify(report), /new corner/);
  report.liveCpu.cases.pop();
  assert.throws(() => verify(report));
});

test('literal IDs are inventory only and command registration is independent of settings', async () => {
  const { compareInputs } = await import('./inputs.mjs');
  const vs = { commands: { ids: ['workbench.action.quickOpenSelectNext'] } };
  const rs = { commands: [], settings: { 'editor.tabSize': 'WiredAndTested' } };
  const a = compareInputs(vs, rs);
  assert.equal(a.stats.functions, 2737);
  assert.equal(a.stats.commands, 1);
  assert.equal(a.stats.common, 0);
  rs.commands = [{ id: vs.commands.ids[0] }];
  assert.equal(compareInputs(vs, rs).stats.common, 1);
});

test('CI refuses a truncated sweep even when its screenshot pairs are complete', async () => {
  const { checkSweep } = await import('./summary.mjs');
  const source = await import('../interaction-audit/scenes.mjs');
  const scenes = Object.keys(source.scenes).map((scene) => ({
    menuTraversal: {roots: 1, nested: 1, projected: 8}, listCoverage: {visited: [120,100], ticks: 4, dwell: 6},
    scene, version: '1.151.1', config: { limit: 0 }, points: 1, plannedPoints: 1, images: 1, samples: 2, pairedPresses: 1,
  }));
  const valid = { scenes, errors: [], counts: { points: 55, plannedPoints: 55, images: 55, samples: 110 } };
  checkSweep(valid);
  for (const change of [{ scene: 'other' }, { config: { limit: 1 } }, { version: '1.150.0' }])
    assert.throws(() => checkSweep({ ...valid, scenes: [{ ...scenes[0], ...change }, ...scenes.slice(1)] }));
  const list = scenes.find(s => s.scene === 'stateQuickRows');
  list.listCoverage.visited[0]--;
  assert.throws(() => checkSweep(valid), /incomplete long list/);
  list.listCoverage.visited[0]++;
  const menu = scenes.find(s => s.scene === 'profiles');
  menu.menuTraversal.nested = 0;
  assert.throws(() => checkSweep(valid), /missing submenu/);
  menu.menuTraversal.nested = 1;
  const keys = scenes.find((s) => s.scene === 'keys');
  keys.pairedPresses = 0;
  assert.throws(() => checkSweep(valid), /pressed-state/);
  keys.pairedPresses = 1;
  keys.moved = 1;
  assert.throws(() => checkSweep(valid), /overlay target moved/);
  delete keys.moved;
  scenes[50].stop = 'menu remained open';
  assert.throws(() => checkSweep(valid), /stopped early/);
  delete scenes[50].stop;
  scenes[0].points = 0;
  assert.throws(() => checkSweep(valid));
});

test('painted results distinguish a collapsed graph and a missing replacement', async () => {
  const { fixtureFields } = await import('./report.mjs');
  const f = (id, rows, labels) =>
    fixtureFields('ui-pair/' + id, { state: { rows } }, { labels: labels.map((t) => [t]) });
  assert.deepEqual(f('m11/scm-panes', [{ text: 'Graph', expanded: 'false' }], ['Graph', 'Auto']), {
    'Graph.auto': [false, true],
  });
  assert.deepEqual(
    f('m12/search-replace', [{ text: 'notes.txt\n1' }, { text: 'theTHE' }], ['1 result in 1 file']),
    { replacementPreviews: [1, 0] },
  );
});
test('fixture commits cannot inherit a worktree, index or Git configuration', () => {
  const env = {
    PATH: '/bin',
    GIT_DIR: '/repo',
    GIT_WORK_TREE: '/repo',
    GIT_INDEX_FILE: 'data',
    GIT_CONFIG_COUNT: '1',
  };
  isolateFixtureGit(env);
  assert.deepEqual(env, { PATH: '/bin' });
});

test('the offline viewer keeps restricted shots annotated and loads three matching images', async (t) => {
  const { publish } = await import('./view.mjs');
  const { Script } = await import('node:vm');
  const root = temporary(t);
  const c = {
    id: 'ui-pair/search', requirements: ['needs <fixture>'], errors: [], planned: 1,
    shots: [{ name: 'hover', seq: 7, fields: { cursor: ['pointer', 'default'] },
      point: [4, 5], preconditions: [], percent: 2 },
      { name: 'aux', seq: 8, unavailable: 'secondary-window', referenceOnly: true },
      { name: 'missing', seq: 9, unavailable: 'window' }],
  };
  publish(root, { summary: { cases: 1, planned: 1, measured: 1 }, results: [c] });
  const html = fs.readFileSync(path.join(root, 'index.html'), 'utf8');
  assert.match(html, /<tr class="note">[^]*环境或输入受限[^]*needs &lt;fixture&gt;/);
  assert.deepEqual(html.match(/[a-z]+-7\.png/g), ['vs-7.png', 'rs-7.png', 'diff-7.png']);
  assert.deepEqual(html.match(/[a-z]+-[89]\.png/g), ['vs-8.png']);
  assert.doesNotThrow(() => new Script(html.split('<script>')[1].split('</script>')[0]));
});

test('reproduce one probe from the suite that actually ran', async () => {
  const { reproduce } = await import('./summary.mjs');
  for (const target of ['--test rokartur_files', '--bin rscode', '--lib']) {
    const cargo = 'cargo test --locked -p ' + (target.startsWith('--bin') ? 'rscode ' : 'rscode-workbench ') + target;
    const command = (cargo + ' -- --include-ignored --nocapture --exact one two --test-threads=1').split(' ');
    assert.equal(reproduce({command}, 'history::example'),
      cargo + ' -- --exact history::example --include-ignored --nocapture');
    assert.throws(() => reproduce({command}, 'one two'));
  }
});

test('frame timing needs release measurements, including failing runs', async () => {
  const { frameTimeRows } = await import('./summary.mjs');
  const run = {
    command: ['cargo', 'test', '--release'],
    known: {settings_scroll_frame_time: 'RK-100'},
    passed: [],
    samples: {settings_scroll_frame_time: {frames:600, distance:60, minimum:100, ms:[1, 18, 18, 19]}},
  };
  for (let i=0; i<11; ++i) {
    run.passed.push('surface' + i);
    run.samples['surface' + i] = {frames:600, distance:6000, minimum:5000, ms:[1,2,3,4]};
  }
  assert.equal(frameTimeRows(run)[0].at(-1), 'RK-100');
  run.unexpected = { [run.passed.pop()]: 'over budget' };
  assert.equal(frameTimeRows(run).at(-1).at(-1), '新失败');
  assert.throws(() => frameTimeRows({...run, command:['cargo', 'test']}));
  run.samples.surface0.frames = 599;
  assert.throws(() => frameTimeRows(run));
  delete run.samples.surface0;
  assert.throws(() => frameTimeRows(run));
});

test('offline workbench index escapes labels and preserves the reproducer and log', async () => {
  const { coveragePage } = await import('./view.mjs');
  const entry = { scope: 'probe', line: 7, evidence: [{
    target: 'files', test: 'picked', filter: 'm::picked', note: '<script>bad()</script>', location: 'files.rs:7',
  }] };
  const behavior = {
    revision: 'edb1012d', tree: 'root/', cases: {'files.rs::picker':entry},
    totals: {probe:1}, runs: {files:{known:{'m::picked':'RK-1'},log:'files.log'}},
    expected_differences:{picked:{panic:'[RK-1] <div>'}},
  };
  const page = coveragePage(behavior, {measured:1}, {measured:2}, {points:3}, (_, filter) => 'test ' + filter);
  assert(page.includes('test m::picked') && page.includes('href="files.log"'));
  assert(page.includes('files.rs#L7') && page.includes('[RK-1] &lt;div&gt;'));
  assert(!page.includes('<script>bad()'));
  behavior.runs.files = { known: {}, unexpected: {'m::picked': '<new>'}, log: 'files.log' };
  assert(coveragePage(behavior, {}, {}, {}, () => '').includes('新失败 &lt;new&gt;'));
});

test('pixel-check preserves fixture names, the appended Git line and both fold commands', (t) => {
  const tmp = temporary(t);
  const scenario = id => all.find(c => c.id === id);
  for (const theme of Object.keys(themes)) {
    const folded = scenario('pixel/folded/' + theme);
    assert.deepEqual(folded.paths, ['folding', 'folding/long.py']);
    assert.deepEqual(folded.steps.flatMap(s => s.hotkey ? [s.hotkey.join('-')] : s.key ? [s.key] : []),
      ['cmd-down', 'up', 'alt-cmd-[', ...Array(12).fill('up'), 'alt-cmd-[']);
    assert.deepEqual(scenario('pixel/git/' + theme).paths, ['gitspace', 'gitspace/notes.txt']);
  }
  const ws = setup(tmp, scenario('pixel/git/dark'), 'vs');
  const original = JSON.parse(fs.readFileSync(new URL('samples.json', import.meta.url)))['workspace/notes.txt'];
  assert.equal(fs.readFileSync(path.join(ws, 'gitspace/notes.txt'), 'utf8'), original + 'changed\n');
  for (const id of ['icons/seti', 'icons/activity-bar-menu', 'm12/icons']) {
    const c = scenario('ui-pair/' + id);
    assert.equal(c.folder, 'seti-files');
    assert.deepEqual(c.paths, ['seti-files']);
  }
  const density = scenario('ui-pair/m11/layout-density');
  const compact = scenario(density.id + '-compact');
  assert.equal(compact.settings['window.density.layout'], 'compact');
  assert.deepEqual(compact.steps, density.steps);
  assert.deepEqual(compact.paths, ['.', 'notes.txt']);
});

test('require the intended product icon contribution and its resolved search glyph', (t) => {
  const tmp = temporary(t);
  for (const [id, font, glyph] of [
    ['ui-pair/icons/product-icons', 'pi-fluent-icons', 0x2711],
    ['steps/product-icons', 'pi-fixture', 0xeb59],
  ]) {
    const c = all.find(c => c.id === id);
    assert.equal(makePlan(c).captureProductIcon, true);
    const state = { searchIconFont: font, searchIcon: glyph };
    assert.deepEqual(preconditions(c, {state}), []);
    for (const invalid of [{}, {...state, searchIconFont:'codicon'}, {...state, searchIcon:92}])
      assert.equal(preconditions(c, {state:invalid}).length, 1);
    for (const side of ['vs', 'rs']) {
      const dir = path.join(tmp, id, side);
      setup(dir, c, side);
      const root = path.join(dir, 'extensions');
      const name = fs.readdirSync(root).find(f => fs.statSync(path.join(root, f)).isDirectory());
      const folder = path.join(root, name, side === 'rs' ? 'extension' : '');
      const manifest = JSON.parse(fs.readFileSync(path.join(folder, 'package.json')));
      assert(!manifest.main && !manifest.browser && !manifest.scripts);
      const [theme] = manifest.contributes.productIconThemes;
      assert.equal(theme.id, c.settings['workbench.productIconTheme']);
      const file = path.join(folder, theme.path);
      const defs = JSON.parse(fs.readFileSync(file));
      assert.equal(parseInt(defs.iconDefinitions.search.fontCharacter.slice(1), 16), glyph);
      assert(fs.existsSync(path.join(path.dirname(file), defs.fonts[0].src[0].path)));
    }
  }
});

test('publisher gallery accepts only the captured Open VSX query and cannot serve packages', async () => {
  const { enableProductOverrides, galleryServer } = await import('./publisher.mjs');
  const bootstrap = 'if(process.env.VSCODE_DEV)try{xA=wb("../product.overrides.json")}catch{}';
  assert.equal(enableProductOverrides(bootstrap), bootstrap.replace('process.env.VSCODE_DEV', 'true'));
  assert.throws(() => enableProductOverrides(bootstrap + bootstrap));
  assert.throws(() => enableProductOverrides('if(process.env.VSCODE_DEV)start()'));
  const server = galleryServer();
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  try {
    const origin = 'http://127.0.0.1:' + server.address().port;
    const body = fs.readFileSync(new URL('./steps/publisher/query.json', import.meta.url));
    const post = (data) => fetch(origin + '/extensionquery', {method: 'POST', body: data});
    const data = await (await post(body)).json();
    assert(data.results[0].extensions.some((p) => p.extensionName === 'vscode-language-pack-de'));
    assert.equal((await post('{}')).status, 400);
    assert.equal((await post('x'.repeat(4096))).status, 413);
    assert.equal((await fetch(origin + '/extension.vsix')).status, 404);
  } finally {
    server.close();
  }
});

test('both translation packs use the same actions, real install layouts and restart in English', (t) => {
  const localized = all.filter((c) => c.locale);
  assert.deepEqual(localized.map((c) => c.locale).sort(), ['nb', 'pl']);
  for (const c of localized) {
    const plan = makePlan(c);
    assert.deepEqual(plan.events, makePlan(localized[0]).events);
    assert.equal(plan.events.find((e) => e.op === 'restart').locale, 'en');
    assert.notEqual(identity(c, plan), identity(c, { ...plan, packHash: '' }));
    const vs = temporary(t), rs = temporary(t);
    setup(vs, c, 'vs');
    setup(rs, c, 'rs');
    const pack = JSON.parse(fs.readFileSync(path.join(vs, 'profile/languagepacks.json')))[c.locale];
    assert.equal(pack.hash, plan.packHash);
    assert.equal(Object.keys(pack.translations).length, c.locale === 'nb' ? 1 : 95);
    const [{ extensionIdentifier: { id }, version }] = pack.extensions;
    const root = path.join(rs, 'extensions', id + '-' + version, 'extension');
    const manifest = JSON.parse(fs.readFileSync(path.join(root, 'package.json')));
    assert(!manifest.main && !manifest.browser && !manifest.scripts);
    for (const item of manifest.contributes.localizations[0].translations)
      assert.deepEqual(fs.readFileSync(path.join(root, item.path)), fs.readFileSync(pack.translations[item.id]));
  }
});

test('translated pane identity, fallback language and untranslated body are distinct', () => {
  const c = { locale: 'nb' };
  const state = { language: { locale: 'nb', headings: [], problemsMessage: 'Fant ingen problemer.' },
    side: 'Søk', tab: 'Problemer', panel: [20, 100, 400, 100], quick: false, menus: [], modal: [] };
  const e = { name: 'problems', state };
  const r = { side: 'Search', tab: 'Problems', quick: false, locale: 'nb', catalogSize: 10, panel: state.panel,
    sideLabels: ['Søk'], labels: [['Problemer', [30, 108]], ['No problems', [30, 140]]] };
  assert.deepEqual(preconditions(c, e), []);
  assert(preconditions(c, { ...e, name: 'english' }).length);
  assert(preconditions(c, { ...e, state: { ...state, side: 'Search' } }).length);
  const fields = differences(state, r);
  assert(!fields.side && !fields.panelTab);
  assert.deepEqual(fixtureFields('', e, r), { problemsMessage: ['Fant ingen problemer.', 'No problems'] });
});

test('language picker, filtered language, real publisher prompt and download order are independent', () => {
  const c = all.find((c) => c.id === 'steps/trusted-publisher');
  const state = { quick: true, languageRows: ['English(en)', 'Deutsch(de)'] };
  assert.deepEqual(preconditions(c, { name: 'picker', state }), []);
  assert(preconditions(c, { name: 'typed', state }).length);
  state.languageRows.shift();
  assert.deepEqual(preconditions(c, { name: 'typed', state }), []);
  state.quick = false;
  const e = { name: 'dialog', state };
  assert(preconditions(c, e).length);
  state.publisherDialog = 'Cancel Trust Publisher & Install Do you trust the publisher "MS-CEINTL"?';
  assert.deepEqual(preconditions(c, e), []);
  const r = { labels: [['Trust Publisher & Install']] };
  assert.throws(() => fixtureFields(c.id, e, r), /VSIX/);
  assert.deepEqual(fixtureFields(c.id, e, { ...r, packageRequests: 1 }), { packageRequestsBeforeTrust: [0, 1] });
  const display = all.find((item) => item.id === 'extensions/ui-display-language');
  assert.deepEqual(display.publisherInputs, c.publisherInputs);
  assert.deepEqual(fixtureFields(display.id, e, { labels: [], packageRequests: 1 }),
    { packageRequestsBeforeTrust: [0, 1], publisherPrompt: [true, false] });
});

test('DOM regions use measured bounds and reject dropped, duplicated or miscounted pixels', async () => {
  const {partition, verifyAreas, areaSummary} = await import('./regions.mjs');
  const nodes = ['part editor', 'title tabs', 'monaco-breadcrumbs', 'part statusbar'].map((cls) =>
    ({cls, box:[0,0,1,1]}));
  const state = {menuDetails:[{menu:{box:[0,0,1,1]}}], hover:{box:[12,20,23,32]}};
  assert.deepEqual(partition(nodes,state).labels,['other','editor','tabs','breadcrumbs','statusbar','hover','menu']);
  assert.deepEqual(partition(null,state,[0,0,10,10]).labels,['other','target','hover','menu']);
  const frame = {path:'runs/a', seq:1, type:'static', areas:{editor:[8,1,2,0,0,1],other:[2,0,0,0,0,0]}};
  const cases = {runs:[{id:'a',shots:[{seq:1,fields:{},total:10,different:1,antiAliased:2}]}]};
  verifyAreas([frame],cases);
  assert.deepEqual(areaSummary([frame,{...frame,limited:true}]),[['静态','编辑区',1,'12.50%',1,2]]);
  for (const bad of [[],[frame,frame],[{...frame,areas:{editor:[10,2,1,0,0,2]}}]]) {
    assert.throws(()=>verifyAreas(bad,cases));
  }
});

test('hotspot viewer links both positions of the same control and escapes names', async () => {
  const {regionPage} = await import('./view.mjs');
  const {Script} = await import('node:vm');
  const event = {scene:'panel',rect:[1,2,3,4],target:'<title>',issues:['region'],point:[1,2],seq:2,
    peer:{seq:3, point:[2,2],kind:'菜单'}};
  const page = regionPage([],{},[],[event,{...event,seq:5}]);
  assert.equal(page.match(/href="interaction\/index.html#panel-[23]"/g).length,2);
  assert(page.includes('&lt;title&gt;'));
  assert.doesNotThrow(()=>new Script(page.split('<script>')[1].split('</script>')[0]));
});

test('sampling coverage needs distinct comparable positions, not repeated or outside clicks', async () => {
  const {actionCoverage} = await import('../interaction-audit/report.mjs');
  const event = (phase, x, issues=[]) => ({phase,point:[x,1],rect:[0,0,2,2],issues,
    vs:{cursor:'pointer'},hit:'button',zone:'panel',key:'panel/1'});
  const actions = [event('dwell',0), event('dwell',0), event('child',1), event('dwell',2), event('edge',0,['excluded']),
    event('press',0), event('release',1), event('context',0,['menu']), event('dwell',1,['uncertain'])];
  assert.deepEqual(actionCoverage(actions)[0],['panel',1,0,1,1,1,0,1]);
  actions.push(event('dwell',1));
  assert.deepEqual(actionCoverage(actions).at(-1),['total',1,1,1,1,1,1,1]);
});

test('all positional image pairs require raw, bounded RGB counts', async () => {
  const { sweepPixels } = await import('./summary.mjs');
  const frame = { image: 'vs.png', rsImage: 'rs.png', rgb: [102400, 204800] };
  assert.deepEqual(sweepPixels([{},frame,{...frame,rgb:[0,0]}], 2), [1,'5.00']);
  assert.throws(() => sweepPixels([frame], 2), /missing sweep images/);
  for (const rgb of [undefined, [-1,0], [1,0], [1,766], [1024001,1024001]])
    assert.throws(() => sweepPixels([{...frame,rgb}], 1), /sweep RGB/);
});
