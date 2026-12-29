import assert from 'node:assert/strict';

export const menuScenes = ['tabsMenu', 'treeMenu', 'manage', 'profiles'];
const row = (t) => t.kind.startsWith('action-menu-item') && t.role?.startsWith('menuitem');
const submenu = (t) => !t.disabled && t.kind.includes('monaco-submenu-item');

// Sample both gutters, all text/shortcut/arrow runs and both sides of each row boundary.
export function menuPoints(t) {
  const [x, y, w, h] = t.rect;
  const points = [[x, t.point[1]], [x + w - 1, t.point[1]], ...[y - 1, y, y + h - 1, y + h].map((py) => [t.point[0], py])];
  for (const r of t.runs) if (r.axis === 'x' && r.inside)
    points.push([Math.floor((r.from + r.end) / 2), t.point[1]]);
  return [...new Map(points.map(p => [p.join(), p])).values()];
}

export async function recordMenu({ plan, targets, step, scan, scope, api }) {
  if (!menuScenes.includes(plan.scene)) return;
  const roots = targets.filter(row);
  const entry = plan.events.find((e) => e.phase === 'entry' && ['click', 'right'].includes(e.op));
  assert(entry, 'missing menu opening input');
  assert(roots.length, 'no menu actions');
  const move = async (t, point, wait, phase, save) => {
    const state = await step('move', wait, point, '', phase, t, save);
    assert(state.menus.length, 'menu closed before ' + t.name);
    return state;
  };
  const sample = async (t) => {
    for (const p of menuPoints(t))
      await move(t, p, 30, 'menuHit', p[1] === t.point[1]);
  };
  const settle = async (t) => {
    await step('move', 80, t.point);
    assert(await api.evaluate((a,v) => a.matches(v), t), 'menu target moved: ' + t.name);
  };
  const first = roots.find((t) => !t.disabled && !submenu(t));
  await settle(first);
  await step('wait', 820, first.point);
  for (const t of roots) await sample(t);
  for (const t of roots.filter(submenu)) {
    await settle(first);
    await settle(t);
    const state = await step('wait', 420, t.point, '', 'submenuOpen', t, true);
    assert.equal(state.menus.length, 2, 'unopened submenu ' + t.name);
    const children = (await scan(scope)).targets.filter((v) => v.depth === 1 && row(v));
    assert(children.length, 'empty submenu ' + t.name);
    for (const child of children) {
      child.owner = 300000 + targets.length;
      child.parent = t.owner;
      targets.push(child);
      await settle(child);
      await move(child, child.point, 140, 'dwell', true);
      await sample(child);
    }
    // Let the 750ms hover-close timer finish before reopening from the keyboard.
    await settle(first);
    await step('wait', 850, first.point);
    await settle(t);
    for (const key of ['ArrowRight', 'ArrowDown', 'ArrowUp', 'End', 'Home', 'ArrowDown', 'ArrowLeft']) {
      const after = await step('key', 220, t.point, key, 'menuKey', t, true);
      assert.equal(after.menus.length, key === 'ArrowLeft' ? 1 : 2, 'submenu key ' + key + ' on ' + t.name);
    }
  }
  await settle(first);
  await step('wait', 820, first.point);
  for (const key of ['Home', 'ArrowUp', 'ArrowDown', 'End', 'ArrowDown', 'ArrowUp'])
    await step('key', 120, first.point, key, 'menuKey', first, true);
  // menu.ts runs a command on mouseup for either button. Only release outside
  // every menu, including flyouts. Never execute a discovered command.
  const end = [704, 766];
  async function reopen() {
    // A displaced row can land outside the other menu. Restore both parents
    // independently instead of sending the next press to the workbench below.
    await step('move', 110, end);
    const closed = await step('key', 280, end, 'Escape', 'menuReset', null, true);
    if (closed.menus.length) await step('key', 300, end, 'Escape');
    await step('move', 120, entry.point);
    const opened = await step(entry.op, 500, entry.point, '', 'menuReopen', null, true);
    assert.equal(opened.menus.length, 1, 'missing root menu after reset');
  }
  for (const t of roots) {
    if (plan.scene === 'profiles' || plan.scene === 'manage') await reopen();
    await settle(t);
    await step('wait', 0, t.point, '', 'ready', t, true);
    await step('down', 55, t.point, '', 'press', t, true);
    const away = await move(t, end, 60, 'drag', true);
    assert(!away.menus.some(({rect:[x,y,w,h]}) =>
      x <= end[0] && end[0] < x+w && y <= end[1] && end[1] < y+h), 'release would hit a menu');
    const state = await step('up', 110, end, '', 'cancel', t, true);
    assert(state.menus.length, 'cancel closed ' + t.name);
  }
  if (plan.scene === 'profiles' || plan.scene === 'manage') await reopen();
  await settle(first);
  await step('wait', 850, first.point);
}

export function checkMenu(scene, targets, events) {
  if (!menuScenes.includes(scene)) return;
  const actionRows = targets.filter(row);
  const projected = [];
  const base = events.find((e) => e.phase === 'base');
  const roots = actionRows.filter((t) => t.parent == null);
  assert(roots.length && roots.length === base.vs.menu[0].length, 'missing visible root actions');
  for (const t of actionRows) {
    const id = scene + '/' + t.owner;
    const rows = events.filter((e) => e.key === id);
    const hits = rows.filter((e) => e.phase === 'menuHit');
    for (const point of menuPoints(t)) {
      const hit = hits.find((e) => e.point.join() === point.join());
      assert(hit && hit.observed?.every((o) => Array.isArray(o.menuPath)), 'missing menu hit ' + id + ' ' + point);
      if (point[1] === t.point[1]) assert(hit.image, 'missing horizontal menu image');
    }
    if (t.parent != null) {
      const dwells = rows.filter(e => e.phase === 'dwell');
      assert.equal(dwells.length, 1, 'missing child hover');
      for (const r of [...dwells,...hits]) {
        const sample = r.relative;
        assert(sample?.parent && sample.label, 'missing independent row check ' + id);
        if (sample.reason) assert(['noHit','parent','missing'].includes(sample.reason));
        else {
          assert(sample.box && sample.point && sample.menuPath, 'incomplete matched row ' + id);
          assert.equal(!!r.image, !!sample.image, 'missing matched row screenshot ' + id);
        }
        projected.push(r);
      }
      continue;
    }
    assert(rows.some((e) => e.phase === 'cancel' && e.image), 'missing press cancellation ' + id);
    if (!submenu(t)) continue;
    const open = rows.find((e) => e.phase === 'submenuOpen');
    const nested = actionRows.filter((v) => v.parent === t.owner);
    assert(nested.length && nested.length === open?.vs.menu[1]?.length, 'missing submenu items ' + id);
    const keys = rows.filter((e) => e.phase === 'menuKey' && e.image);
    assert.deepEqual(keys.map(e => e.input), ['ArrowRight', 'ArrowDown', 'ArrowUp', 'End', 'Home', 'ArrowDown', 'ArrowLeft']);
    assert(keys.slice(0, -1).every((e) => e.vs.menu.length === 2) && keys.at(-1).vs.menu.length === 1,
      'lost menu keyboard focus ' + id);
  }
  assert.deepEqual(events.filter((e) => e.phase === 'menuKey' && e.image &&
    !roots.some(t => submenu(t) && e.key === scene + '/' + t.owner)).map(e => e.input),
    ['Home', 'ArrowUp', 'ArrowDown', 'End', 'ArrowDown', 'ArrowUp']);
  const matched = projected.filter(r => !r.relative.reason);
  const dwell = projected.filter(r => r.phase === 'dwell');
  return { roots: roots.length, nested: actionRows.length - roots.length,
    projected: matched.length, changed: matched.filter(r => r.relative.signal).length,
    centers: dwell.filter(r => !r.relative.reason && !r.relative.signal).length,
    unavailable: dwell.filter(r => r.relative.reason).map(r => r.relative.label) };
}

const name = (s) => (s || '').trim().replace(/(…|\.\.\.)$/, '').replace(/\s+/g, ' ').toLowerCase();

export function compareMenu(e, r, target) {
  const expected = e.state.menuPath ?? [];
  const actual = r.menuPath ?? [];
  // If the intended flyout never appeared, its child coordinates are on a
  // different surface. Report the opening failure once, keep the child frames.
  if (target?.parent != null && (expected.length < 2 || actual.length < 2 ||
      name(r.submenuParent) !== name(expected[0]))) return 'uncertain';
  if (expected.length !== actual.length) return 'menuDepth';
  if (expected.some((item, i) => name(item) !== name(actual[i]))) return 'menuFocus';
}
