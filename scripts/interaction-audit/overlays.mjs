import assert from 'node:assert/strict';
import { checkPanelClicks } from './panel.mjs';
import { listScenes, navigation, navigationPath, navigationPoints, probes } from './scenes.mjs';

// VS Code's MenuActionViewItem can dispatch on mouseup even for a right button.
// Only exercise reversible entries, never arbitrary commands that appear here.
export function actions(scene, t) {
  if (t.parent != null) return;
  const { role, name, kind, disabled } = t;
  if (role === 'menuitem') {
    if (disabled || kind.includes('monaco-submenu-item')) return 'menu';
    if (scene === 'treeMenu' && name.startsWith('Open to the Side')) return 'last';
    return;
  }
  if (scene === 'keys') {
    if (role === 'listitem' || kind.startsWith('input.')) return 'focus';
    if (role === 'button' && kind.endsWith('codicon-keybindings-edit')) return 'dialog';
    if (role === 'checkbox') return 'context'; // existing toggle traversal
  }
  if (scene === 'settings') {
    if (role === 'tab' || (role === 'treeitem' && name.endsWith(', group'))) return 'focus';
    if (kind.startsWith('view-lines.')) return 'focus';
    if (kind.includes('codicon-preferences-filter')) return 'popup';
    if (role === 'treeitem' || role === 'checkbox') return 'context';
  }
  if (['settings', 'keys'].includes(scene) && role === 'button') {
    if (kind.includes('codicon-close')) return 'last';
    if (kind.includes('codicon-screen-full')) return 'maximize';
    return 'context';
  }
  if (scene === 'auxiliary' && role === 'button') {
    if (kind.includes('codicon-auxiliarybar-maximize')) return 'maximize';
    if (kind.includes('codicon-auxiliarybar-close')) return 'last';
  }
  if (scene === 'notifications' && role === 'button')
    return disabled ? 'context' : kind.includes('notifications-hide') ? 'last' : 'popup';
  if (['palette', 'quickOpen'].includes(scene) && kind === 'input') return 'focus';
  if (scene === 'quickOpen' && role === 'option' && name.startsWith('app.ts ')) return 'last';
  if (scene === 'customize' && role === 'button' && kind.includes('codicon-close')) return 'last';
  // QuickInputList treats right-click on an option as acceptance.
  if (scene === 'palette' && role === 'option' && name.startsWith('Add Cursor Above,'))
    return 'last';
  if (['palette', 'quickOpen', 'customize'].includes(scene) && ['button', 'option'].includes(role))
    return 'hover';
}

export async function recordOverlays({ plan, scope, step, api, enter, base, targets }) {
  const { scene, events } = plan;
  const entries = targets.map((t) => [t, actions(scene, t)]).filter(([, action]) => action);
  if (!entries.length) return;
  const matches = (t) => api.evaluate((a, target) => a.matches(target), t);
  const closeMenu = async (state, t) => {
    // Escape on a shadow-root menu can also dismiss the preferences editor.
    const header = targets.find((v) => v.kind.startsWith('monaco-icon-label.codicon-'));
    if (base.preferences && state.menus.length && header) {
      const [x, y, w] = header.rect;
      const blank = [x + w - 8, y + Math.floor(header.rect[3] / 2)];
      if (!state.menus.some(({ rect: [u, v, width, height] }) =>
        blank[0] >= u && blank[0] < u + width && blank[1] >= v && blank[1] < v + height))
        state = await step('click', 240, blank, '', 'backdrop', null, true);
    }
    for (let i = 0; state.menus.length && i < 3; i++)
      state = await step('key', 260, t.point, 'Escape', 'escape', t, true);
    assert(!state.menus.length, 'unclosed context menu: ' + t.name);
    assert(!base.preferences || state.preferences, 'lost preferences after ' + t.name);
  };
  const visit = async (t, action) => {
    await enter(t);
    await step('move', t.reveal ? 140 : 80, t.point);
    if (!await matches(t)) {
      await step('move', 210, [704, 730]);
      await enter(t);
      await step('move', 120, t.point);
      if (!await matches(t)) {
        const { hit, label } = await api.evaluate((a, p) => a.state(p), t.point);
        (plan.moved ??= []).push({ owner: t.owner, action, hit, label });
        return false;
      }
    }
    await step('wait', 0, t.point, '', 'ready', t, action !== 'hover' && action !== 'context');
    return true;
  };
  const click = async (t, wait) => {
    await step('down', 65, t.point, '', 'press', t, true);
    return step('up', wait, t.point, '', 'release', t, true);
  };
  // Sample the label side as well as the row centre, including hover-only tools.
  // A context click on the TOC scrolls the details pane to that group.
  const inToc = ([t]) => Number(t.role === 'treeitem' && t.name.endsWith(', group'));
  if (scene === 'settings') entries.sort((a,b) => inToc(a) - inToc(b));
  for (const [t, action] of entries) {
    const [x, , w] = t.rect;
    if (w < 4 || !await visit(t, 'hover')) continue;
    const point = [x + Math.floor(w / 4), t.point[1]];
    await step('wait', plan.config.delay + 130, t.point, '', 'dwell', t, true);
    if (await matches({ ...t, point })) {
      await step('move', 30, point, '', 'child', t);
      await step('wait', plan.config.delay + 130, point, '', 'dwell', t, true);
    }
    if (base.menus.length || scene === 'auxiliary' || action === 'hover' ||
        (base.quick && t.kind !== 'input')) continue;
    if (!await visit(t, 'context')) continue;
    const before = events.at(-1).state;
    const result = await step('right', 220, t.point, '', 'context', t, true);
    await closeMenu(result, t);
    if (scene === 'settings' && t.name.startsWith('Editor Format On Save.')) {
      // settingsTree.ts handles mousedown over description text, including
      // the secondary button. Repeat at the same point to restore the fixture.
      assert.notEqual(result.formatOnSave, before.formatOnSave, 'description click had no effect');
      // The accessible row name now includes its modified decoration.
      const current = await step('wait', 650, t.point, '', 'ready', t);
      assert(current.hit === before.hit && current.label === before.label &&
        current.formatOnSave === result.formatOnSave, 'format-on-save description moved');
      const restored = await step('right', 800, t.point, '', 'restore', t, true);
      assert.equal(restored.formatOnSave, before.formatOnSave);
    }
  }
  // Leave the actions that move or close the surface until the end.
  // Expand the table of contents from below to preserve earlier group positions.
  if (scene === 'settings') entries.reverse();
  for (const policy of ['focus', 'menu', 'dialog', 'maximize', 'popup', 'last']) {
    for (const [t, action] of entries) {
      if (action !== policy || !await visit(t, action)) continue;
      if (action === 'last' && t.role === 'button') {
        const end = [t.rect[0] - 8, t.point[1]];
        await step('down', 65, t.point, '', 'press', t, true);
        await step('move', 145, end, '', 'drag', t, true);
        const cancelled = await step('up', 290, end, '', 'cancel', t, true);
        for (const field of ['preferences', 'maximized', 'notifications', 'quick', 'auxiliary', 'editorVisible'])
          assert.equal(cancelled[field], base[field], 'drag-off changed ' + field);
        assert.equal(cancelled.menus.length, 0, 'drag-off opened adjacent menu');
        if (!await visit(t, action)) continue;
      }
      let after = await click(t, action === 'dialog' ? 450 : 315);
      // Opening the editor can replace a hovered pencil between down and up.
      // Keep that release, then recheck the hit before a second attempt.
      if (action === 'dialog' && after.preferences && !after.recorder && !after.menus.length) {
        assert(await visit(t, action), 'missing pencil after row focus');
        after = await click(t, 650);
      }
      if (scene === 'keys' && t.role === 'listitem')
        assert(after.shortcutTitle && t.name.startsWith(after.shortcutTitle), 'wrong row: ' + t.name);
      if (scene === 'settings' && t.role === 'tab') assert.equal(after.scopeTab, t.name);
      if (action === 'dialog' || action === 'popup') {
        assert(after.recorder || after.menus.length || after.quick, 'expected popup on ' + t.name);
        if (after.menus.length) await closeMenu(after, t);
        else {
          const dismissed = await step('key', 420, t.point, 'Escape',
            action === 'dialog' ? 'dismiss' : 'escape', t, true);
          if (action === 'dialog') {
            assert(!dismissed.recorder, 'recorder remained open');
            if (!dismissed.preferences) {
              await step('key', 80, t.point, 'Meta+k', 'entry', null, true);
              const reopened = await step('key', 650, t.point, 'Meta+s', 'entry', null, true);
              assert(reopened.preferences && !reopened.recorder, 'could not reopen shortcuts');
            }
          }
        }
      } else if (action === 'maximize') {
        const restored = await api.evaluate((a, selector) => a.inventory(selector).targets.find(
          (v) => v.role === 'button' && /^Restore (Modal Editor|Secondary Side Bar)/.test(v.name)), scope);
        assert(restored && await matches(restored), 'missing restore button');
        await step('move', 65, restored.point);
        const resized = await step('click', 420, restored.point, '', 'restore', null, true);
        assert.equal(resized.maximized, base.maximized);
        assert.equal(resized.editorVisible, base.editorVisible);
        assert(await matches(t), 'maximize button did not return');
      } else if (scene === 'quickOpen' && action === 'last') {
        assert(!after.quick && after.activeFile === 'app.ts');
        // A right click accepts an option. Require a different active file to
        // distinguish opening the selection from merely dismissing the picker.
        await step('key', 180, t.point, 'Escape');
        await step('key', 380, t.point, 'Meta+p', 'entry', null, true);
        await step('text', 520, t.point, 'lib.rs', 'entry', null, true);
        const file = await api.evaluate((a, selector) => a.inventory(selector).targets.find(
          (v) => v.role === 'option' && /^lib\.rs\b/.test(v.name)), scope);
        assert(file, 'missing fixture file in reopened picker');
        file.owner = 200000 + targets.length;
        targets.push(file);
        assert(await visit(file, 'context'), 'lost fixture file on reopen');
        const opened = await step('right', 420, file.point, '', 'context', file, true);
        assert(!opened.quick && !opened.menus.length && opened.activeFile === 'lib.rs',
          'right-click did not open fixture file');
      } else if (action === 'menu' && !after.menus.length) break;
    }
  }
}

// Check delivery independently of parity. A missing popup is a product signal,
// a missing press or release in the trace is a broken capture.
export function checkOverlayEvents(events, targets, scene, config) {
  if (navigation.includes(scene)) {
    const hit = (t, p, phase) => events.some((e) => e.key === scene + '/' + t.owner &&
      e.point.join() === p.join() && e.phase === phase && e.image);
    for (const {t, p} of navigationPath(scene, targets)) {
      assert(hit(t, p, 'ready'), 'missing navigation press ' + p);
      for (const point of navigationPoints(scene, t, p)) {
        assert(hit(t, point, 'dwell'), 'missing navigation hover ' + point);
        if (t.name !== 'Ports') assert(hit(t, point, 'context'), 'missing navigation context ' + point);
      }
    }
  } else if (config && !Object.hasOwn(listScenes, scene)) {
    // Rebuild the initial plan independently of the extra points, excluding
    // the second file that is discovered only after reopening Quick Open.
    const expected = probes(targets.filter((t) => t.owner < 200000), config);
    const sampled = new Set(events.filter((e) => ['center', 'edge', 'seam', 'child'].includes(e.phase))
      .map((e) => e.point.join()));
    for (const { point } of expected) assert(sampled.has(point.join()), 'lost position ' + scene + ' ' + point);
  }
  const count = (phase) => events.filter((e) => e.phase === phase).length;
  const prepared = events.filter((e) => e.phase === 'ready' && e.image);
  checkPanelClicks(scene, targets, prepared, events);
  assert(prepared.length && count('release'), 'missing overlay clicks: ' + scene);
  for (const before of prepared) {
    const i = events.indexOf(before);
    const press = events[i + 1], end = events[i + 2]?.phase === 'drag' ? events[i + 3] : events[i + 2];
    assert(press?.phase === 'press' && press.pressDelta?.length === 2 &&
      ['release', 'cancel'].includes(end?.phase) && before.key === press.key &&
      press.key === end.key && press.image && end.image, 'incomplete click: ' + before.key);
  }
  const done = (t, phase) => events.find((e) => e.key === scene + '/' + t.owner && e.phase === phase);
  for (const t of targets) {
    const action = actions(scene, t);
    if (!action || action === 'hover') continue;
    if (action !== 'context') assert(done(t, 'release'), 'unreleased ' + t.name);
    if (action === 'last' && t.role === 'button') assert(done(t, 'cancel'), 'missing drag-off');
    if (action === 'dialog') assert(done(t, 'dismiss'), 'missing recorder dismissal');
    if (t.role !== 'menuitem' && !(action === 'last' && ['palette', 'customize', 'quickOpen'].includes(scene)))
      assert(done(t, 'context'), 'missing right click: ' + t.name);
  }
  if (scene === 'keys') assert(count('dismiss') && events.some((e) =>
    e.phase === 'release' && e.observed?.[0].shortcutTitle), 'missing focused command');
  if (scene === 'settings') for (const scope of ['User', 'Workspace'])
    assert(events.some((e) => e.phase === 'release' && e.observed?.[0].scopeTab === scope), 'missing ' + scope);
  if (scene === 'quickOpen') assert(events.some((e) => e.phase === 'context' &&
    e.observed?.[0].activeFile === 'lib.rs'), 'missing accepted file');
  return prepared.length;
}
