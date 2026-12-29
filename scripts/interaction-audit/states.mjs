// Stateful routes drive real workbench targets and retain each resulting inventory.
import assert from 'node:assert/strict';

export async function recordStates({ page, plan, scope, step, scan, base }) {
  const { scene, events, inventory } = plan;
  const reached = (plan.reached = []);
  const points = new Set();
  const editor = inventory.targets.find((t) => t.kind.startsWith('view-lines.'));
  async function act(op, phase, target, point = target?.point, key = '', wait = 300) {
    const state = await step(op, wait, point, key, phase, target, true);
    const event = events.at(-1);
    points.add(event.point.join());
    const next = await scan(scene.startsWith('stateBlur') ? scope + ',.part.editor' : scope);
    reached.push({ seq: event.seq, targets: next.targets });
    return state;
  }
  if (scene.endsWith('Rows')) {
    await listRoute({ plan, scope, scan, step, act, base, points });
  } else if (scene === 'stateScroll') {
    assert(editor);
    let y = base.scrollY;
    for (const delta of [180, 240, -120]) {
      const { scrollY } = await act('scroll', 'scroll', editor, editor.point, String(delta), 500);
      assert((scrollY - y) * delta > 0, 'editor did not scroll ' + JSON.stringify({ y, scrollY, delta }));
      y = scrollY;
    }
  } else if (scene === 'stateModifiers') {
    assert(editor);
    for (const key of [
      'Shift+ArrowRight',
      'Shift+ArrowRight',
      'Shift+ArrowRight',
      'Shift+ArrowLeft',
      'ArrowRight',
    ]) {
      const state = await act('key', 'modifier', editor, undefined, key);
      assert.equal(state.selectedText, key.startsWith('Shift+'), key);
    }
  } else if (scene === 'stateReorder') {
    const tabs = inventory.targets.filter((t) => t.role === 'tab' && t.kind.startsWith('tab.'));
    assert.equal(tabs.length, 2, 'expected two editor tabs');
    const [first, last] = tabs.sort((a, b) => a.rect[0] - b.rect[0]);
    const [x, y] = last.point;
    const end = first.rect[0] + Math.floor(first.rect[2] / 4);
    await act('down', 'press', last);
    for (const px of [x - 12, first.point[0], end + 4, end])
      await act('move', 'drag', last, [px, y], '', 100);
    const state = await act('up', 'release', last, [end, y], '', 450);
    assert.deepEqual(state.tabs, [...base.tabs].reverse(), 'editor tabs did not reorder');
  } else if (scene === 'stateDrag' || scene === 'stateSash') {
    const sash = scene === 'stateSash';
    const target = sash ? inventory.targets.find((t) => t.kind.includes('primary-sidebar-sash')) : editor;
    assert(target);
    let [x, y] = target.point;
    let distance = 80;
    if (!sash) {
      const line = page.locator('.part.editor .view-line > span').first();
      const box = await line.boundingBox({ timeout: 3000 });
      assert(box && box.width > 0);
      x = Math.floor(box.x + box.width / 8);
      y = Math.floor(box.y + box.height / 2);
      distance = Math.floor(box.width / 2);
    }
    await act('down', 'drag', target, [x, y]);
    for (const fraction of [0.25, 0.75, 1])
      await act('move', 'drag', target, [x + Math.round(distance * fraction), y]);
    const state = await act('up', 'release', target, [x + distance, y]);
    if (sash) assert(state.sidebarWidth > base.sidebarWidth, 'sash did not move');
    else assert(state.selectedText, 'drag did not select text');
  } else if (scene.startsWith('stateBlur')) {
    assert(base.focused && (base.menus.length || base.quick), 'expected focused overlay');
    const blurred = await act('blur', 'blur');
    assert(!blurred.focused && !blurred.menus.length && !blurred.quick, 'overlay remained open');
    assert((await act('focus', 'focus')).focused);
  } else if (scene === 'stateFiles') {
    assert.equal(base.hasAdded, false);
    assert((await act('create', 'mutate')).hasAdded);
    assert(!(await act('remove', 'mutate')).hasAdded);
  } else if (scene === 'stateLayout') {
    const toggle = (key) => act('key', 'modifier', null, undefined, key, 550);
    assert(!(await toggle('Meta+b')).side);
    assert((await toggle('Meta+Alt+b')).auxiliary);
    assert((await toggle('Meta+Backslash')).groups > base.groups);
  } else throw new Error('Unimplemented state route ' + scene);
  plan.distinctPoints = points.size;
}

export const listSize = 120;

// At the top edge two identical half-visible lines can have their centers
// on opposite sides of Chromium's fractional clip. Keep the raw rows and RGB.
export function listDifference(expected, actual, clip) {
  if (expected.length === actual.length && expected.every(([file], i) => file === actual[i][0])) return;
  if (clip && expected.length && actual.length === expected.length + 1 &&
      Math.abs(actual[0][1] - clip[1]) <= 1 && expected.every(([file,y], i) =>
        file === actual[i+1][0] && Math.abs(y - actual[i+1][1]) <= 1)) return 'listEdge';
  return 'listWindow';
}

export function listShift(before, after) {
  const now = new Map(after);
  const shifts = before.filter(([name]) => now.has(name)).map(([name,y]) => y - now.get(name));
  if (!shifts.length) return null;
  return shifts.sort((a,b) => a-b)[Math.floor(shifts.length/2)];
}

async function listRoute({ plan, scope, scan, step, act, base, points }) {
  const quick = plan.scene === 'stateQuickRows';
  const originals = plan.inventory.targets;
  const seen = new Map();
  async function locate(state) {
    const rows = state.listRows;
    assert(rows.length >= 4, 'missing fixture rows in ' + plan.scene);
    const [name, y] = rows[Math.floor(rows.length / 2)];
    const item = (await scan(scope)).targets.find((t) => t.role === (quick ? 'option' : 'treeitem') &&
      t.name.includes(name) && Math.abs(t.point[1] - y) <= 1);
    assert(item, 'lost visible row ' + name + ' at ' + y);
    const id = name + '/' + item.rect.join();
    if (!seen.has(id)) {
      const found = originals.find((t) => t.role === item.role && t.rect.join() === item.rect.join() && t.name === item.name);
      if (!found) {
        item.owner = 400000 + originals.length;
        originals.push(item);
      }
      seen.set(id, found || item);
    }
    return seen.get(id);
  }
  const names = new Set(base.listRows.map(([name]) => name));
  const start = await locate(base);
  let current = base;
  let delta = 120, stalled = 0;
  for (let i = 1; i <= 3 * listSize; i++) {
    // Chromium can send wheelDeltaY=120 for both tiny and very large wheel
    // requests. Drive actual notches until every file has been seen.
    const result = await step('scroll', 300, start.point, String(delta), 'scroll', null, true);
    plan.reached.push({ seq: plan.events.at(-1).seq });
    points.add(start.point.join());
    const shift = listShift(current.listRows, result.listRows);
    assert(shift !== null && shift * delta >= 0, 'unknown or reversed scroll ' + i);
    for (const [name] of result.listRows) names.add(name);
    current = result;
    const lastPage = delta > 0 && names.size === listSize;
    const atStart = delta < 0 && JSON.stringify(result.listRows) === JSON.stringify(base.listRows);
    if (!shift && !atStart) {
      assert(++stalled < 4, 'list stalled after ' + names.size + ' files');
      await step('move', 200, start.point);
      continue;
    }
    stalled = 0;
    if (!lastPage && !atStart && i !== 1 && i % 8 !== 0) continue;
    const next = await locate(result);
    const [x,,w] = next.rect;
    const point = [x + Math.floor(w * 0.36), next.point[1]];
    for (const p of [[x + 8, next.point[1]], point]) {
      await step('move', 70, p, '', 'child', next);
      const hovered = await step('wait', plan.config.delay + 130, p, '', 'dwell', next, true);
      points.add(p.join());
      assert.deepEqual(hovered.listRows, result.listRows, 'unstable rows after scroll');
    }
    if (!quick) {
      const menu = await step('right', 150, point, '', 'context', next, true);
      assert(menu.menus.length, 'missing file row menu');
      await step('key', 360, point, 'Escape');
      await step('move', 120, [start.point[0] - 40, start.point[1]]);
      const returned = await step('move', 150, start.point, '', 'returnList', null, true);
      assert(!returned.menus.length, 'menu still open before scroll');
    }
    if (lastPage) delta = -120;
    if (atStart) break;
  }
  assert.equal(names.size, listSize);
  assert.deepEqual(current.listRows, base.listRows, 'list did not return to its starting viewport');
  const last = await locate(current);
  const p = [last.rect[0] + Math.floor(last.rect[2] * 0.36), last.point[1]];
  await step('move', 130, p);
  await step('wait', 0, p, '', 'ready', last, true);
  await step('down', 65, p, '', 'press', last, true);
  const after = await act('up', 'release', last, p, '', 650);
  if (plan.scene === 'stateSearchRows') assert.notDeepEqual(after.listRows, current.listRows);
  else assert(after.activeFile.includes(last.name.match(/probe-row-\d{3}\.txt/)[0]), 'wrong file after scrolling');
}

// Require the live run to visit every fixture file and return, independent
// of how many wheel events the two widgets actually consume.
export function checkListEvents(scene, rows) {
  const snapshots = rows.filter(r => ['base', 'scroll'].includes(r.phase));
  const first = snapshots[0], last = snapshots.at(-1);
  assert(first?.phase === 'base' && last?.phase === 'scroll', 'missing long list trace');
  const visited = [new Set(), new Set()];
  const wheel = snapshots.slice(1);
  let reverse = false;
  for (const row of snapshots) {
    assert(row.image && row.observed?.length === 2, 'missing long list image or observation');
    row.observed.forEach(({listRows}, i) => {
      assert(Array.isArray(listRows), 'missing list instrumentation');
      for (const [file,y] of listRows) {
        if (i === 1) assert(row.listClip && y >= Math.floor(row.listClip[1]) &&
          y < row.listClip[1] + row.listClip[3], 'replay label outside its list');
        visited[i].add(file);
      }
    });
    if (row === first) continue;
    assert(row.wheel?.overList, 'wheel missed list');
    assert(Math.abs(row.wheel.wheelDeltaY) === 120 &&
      row.logicalScroll === -row.wheel.wheelDeltaY * 50 / 120, 'unexpected wheel delivery');
    if (row.wheel.wheelDeltaY > 0) reverse = true;
    else assert(!reverse, 'wheel direction');
  }
  assert(reverse && wheel[0].wheel.wheelDeltaY < 0, 'missing return scroll');
  for (let i = 0; i < listSize; i++)
    assert(visited[0].has('probe-row-' + String(i).padStart(3,'0') + '.txt'), 'missed reference row ' + i);
  assert.deepEqual(last.observed[0].listRows, first.observed[0].listRows, 'wrong first page');
  const dwell = rows.filter(r => r.phase === 'dwell' && r.image);
  assert(dwell.length >= 6 && dwell.length % 2 === 0, 'missing row probes');
  for (let i = 0; i < dwell.length; i += 2) {
    const a = dwell[i], b = dwell[i+1];
    assert(a.key === b.key && a.point[0] !== b.point[0] && a.point[1] === b.point[1], 'missing row sub-region');
    if (scene !== 'stateQuickRows') {
      assert(rows.some(r => r.phase === 'context' && r.image && r.key === b.key && r.seq === b.seq + 1), 'missing row context');
      assert(rows.some(r => r.phase === 'returnList' && r.image && r.seq === b.seq + 4), 'missing menu return');
    }
  }
  assert(dwell.at(-1).seq > last.seq && rows.at(-1).phase === 'release', 'missing final row selection');
  const comparable = wheel.filter(r => r.listShift?.every(Number.isFinite) && !r.issues.includes('uncertain'));
  return { visited: visited.map(v => v.size), ticks: wheel.length, comparable: comparable.length,
    different: comparable.filter(r => r.issues.includes('listShift')).length, dwell: dwell.length };
}
