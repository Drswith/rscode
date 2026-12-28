import test from 'node:test';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import assert from 'node:assert/strict';
import { probes, leftPolicy } from './scenes.mjs';
import { compare, analyse, regions, reviewMenus, identicalHovers, menuCheck } from './report.mjs';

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
