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
  if (scene === 'stateScroll') {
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
