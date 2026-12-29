// Only entry paths are curated. Targets and coordinates are read from the live view.
const side = '.part.sidebar',
  panel = '.part.panel',
  editor = '.part.editor';
const term = 'Control+Backquote';
const click = (selector, name) => ({ selector, name });
const tab = (name) => click(panel + ' .action-item', name);
const files = side + ' .monaco-list-row';
const changed = click(files, 'lib.rs');
const pref = '.settings-editor,[role=dialog],.modal-editor-part,.keybindings-editor';
export const listScenes = {
  stateExplorerRows: [side],
  stateChangesRows: [side, 'Control+Shift+g'],
  stateSearchRows: [side, 'Meta+Shift+f', { text: 'ROWMARK' }, 'Enter'],
  stateQuickRows: ['.quick-input-widget', 'Meta+p', { text: 'probe-row-' }],
};
export const scenes = {
  ...listScenes,
  graphActions: [side + ' .monaco-list-row:has(.history-item-current)', 'Control+Shift+g'],
  terminalToolbar: [panel + ' .monaco-dropdown-with-primary', term],
  statusWithPanel: ['.part.statusbar', term],
  cancelPress: ['.part.titlebar'],
  resize: ['.monaco-sash.primary-sidebar-sash'],
  customize: ['.quick-input-widget', click('.part.titlebar .codicon-configure-layout-icon')],
  breadcrumbs: ['.monaco-breadcrumbs-picker', click('.monaco-breadcrumb-item.file')],
  replace: [
    side,
    'Meta+Shift+f',
    click(side + ' .toggle-replace-button'),
    click(side + ' .codicon-search-details'),
  ],
  findReplace: ['.find-widget.visible', 'Meta+Alt+f'],
  profiles: ['.monaco-menu', term, click(panel + ' .codicon-chevron-down')],
  activitySwitch: ['.part.activitybar'],
  panelSwitch: [panel, term],
  fileOpen: [side],
  layoutButtons: ['.part.titlebar'],
  shell: ['.part.titlebar,.part.activitybar,.part.statusbar,.monaco-sash'],
  explorer: [side],
  editor: [editor],
  search: [side, 'Meta+Shift+f'],
  results: [side, 'Meta+Shift+f', { text: 'greet' }, 'Enter'],
  scm: [side, 'Control+Shift+g'],
  debug: [side, 'Meta+Shift+d'],
  extensions: [side, 'Meta+Shift+x'],
  terminal: [panel, term],
  problems: [panel, term, tab('Problems')],
  output: [panel, term, tab('Output')],
  console: [panel, term, tab('Debug Console')],
  multi: [panel, term, click(panel + ' .codicon-plus')],
  splitTerminal: [panel, term, click(panel + ' .codicon-split-horizontal')],
  splitEditor: [editor, 'Meta+Backslash'],
  auxiliary: ['.part.auxiliarybar', 'Meta+Alt+b'],
  diff: [editor, 'Control+Shift+g', changed],
  find: ['.find-widget.visible', 'Meta+f'],
  palette: ['.quick-input-widget', 'Meta+Shift+p'],
  quickOpen: ['.quick-input-widget', 'Meta+p', { text: 'app' }],
  settings: [pref, 'Meta+,'],
  keys: [pref, 'Meta+k', 'Meta+s'],
  notifications: ['.notifications-center', 'Meta+Shift+p', { text: 'Show Notifications' }, 'Enter'],
  tabsMenu: ['.monaco-menu', { selector: '.tabs-container .tab', button: 'right' }],
  treeMenu: ['.monaco-menu', { ...changed, button: 'right' }],
  manage: ['.monaco-menu', click('.part.activitybar .codicon-settings-view-bar-icon')],
  wideEditor: [editor, 'Meta+b'],
  stateWindow: [panel, term],
  stateScroll: [editor],
  stateModifiers: [editor],
  stateDrag: [editor],
  stateReorder: [editor + ' .tabs-container', changed],
  stateSash: ['.monaco-sash.primary-sidebar-sash'],
  stateBlurMenu: ['.monaco-menu', { selector: '.tabs-container .tab', button: 'right' }],
  stateBlurQuick: ['.quick-input-widget', 'Meta+p'],
  stateFiles: [side],
  stateLayout: ['.part.titlebar,.part.editor,.part.sidebar,.part.auxiliarybar'],
};
export function probes(targets, { dense = false } = {}) {
  const points = new Map();
  function add(t, point, type) {
    if (point[0] < 0 || point[1] < 0 || point[0] >= 1280 || point[1] >= 800) return;
    const id = point.join(',');
    if (!points.has(id) || (type === 'seam' && points.get(id).type === 'edge'))
      points.set(id, { point, type, owner: t.owner });
  }
  // Prefer the smallest owner at a shared centre. Do not merge different
  // positions inside a row (twistie, label, badge, empty span, trailing tools).
  const ordered = [...targets].sort(
    (a, b) => a.rect[2] * a.rect[3] - b.rect[2] * b.rect[3] || Number(!!b.name) - Number(!!a.name),
  );
  for (const t of ordered) add(t, t.point, 'center');
  for (const t of ordered) {
    const [x, y, w, h] = t.rect;
    for (const r of t.runs) {
      if (!r.inside || (r.axis === 'y' && h > 80 && !dense)) continue;
      const at = (i) => (r.axis === 'x' ? [i, y + Math.floor(h / 2)] : [x + Math.floor(w / 2), i]);
      if (r.axis === 'x' && w <= 45 && h <= 45 && (r.from > x || r.end < x + w - 1)) {
        add(t, at(r.from), 'seam');
        add(t, at(r.end), 'seam');
      }
      if (r.axis === 'x' && w > 28 && h <= 55) add(t, at(Math.floor((r.from + r.end) / 2)), 'child');
      if (dense || (w <= 45 && h <= 45 && r.axis === 'x')) {
        for (const i of [r.from - 1, r.from, r.end, r.end + 1]) add(t, at(i), 'edge');
      }
    }
  }
  return [...points.values()];
}

// Never execute arbitrary commands discovered in menus, editors, terminals or
// extensions. Left clicks only exercise reversible controls in the fixture.
export function leftPolicy(t) {
  if (t.disabled) return null;
  if (/monaco-custom-toggle|codicon-(case-sensitive|whole-word|regex|preserve-case)\b/.test(t.kind))
    return 'toggle';
  if (
    /codicon-(ellipsis|filter|chevron-down|toolbar-more)\b/.test(t.kind) &&
    /More Actions|Filter|Launch Profile|Views and More|Additional Actions/i.test(t.name)
  )
    return 'popup';
  if (
    /statusbar-item/.test(t.kind) &&
    /^(Select Indentation|Spaces:|UTF-8|LF$|Ln |TypeScript$|Notifications$)/.test(t.name)
  )
    return 'popup';
  return null;
}

export const navigation = ['activitySwitch', 'panelSwitch', 'fileOpen', 'layoutButtons'];
export function navigationPath(scene, targets) {
  const paths = [];
  const seen = new Set();
  const add = (t, p) => {
    if (!seen.has(p.join())) {
      paths.push({ t, p });
      seen.add(p.join());
    }
  };
  for (const t of targets) {
    if (scene === 'fileOpen' && t.role === 'treeitem' && /\.(rs|ts|md)$/.test(t.name)) {
      // A preview starts at a fresh tab on the next file. Exercise the icon
      // side before the text to avoid treating an already-open preview as new.
      const row = targets.find((v) => v.kind.includes('monaco-icon-label') && v.rect[1] === t.rect[1]);
      if (row?.iconWidth) add(t, [row.rect[0] + Math.floor(row.iconWidth / 2), t.point[1]]);
      add(t, t.point);
    } else if (
      scene === 'layoutButtons' &&
      /^Toggle (Primary Side Bar|Secondary Side Bar|Panel)/i.test(t.name)
    ) {
      add(t, t.point);
    } else if (t.role === 'tab' && ['activitySwitch', 'panelSwitch'].includes(scene)) add(t, t.point);
  }
  return paths;
}

export function navigationPoints(scene, t, p) {
  if (scene === 'fileOpen' || t.name === 'Ports') return [p];
  const [x,,w] = t.rect;
  if (scene === 'panelSwitch') {
    // The neighbouring tab can still receive clicks inside this tab's padding.
    const label = t.runs.find((r) => r.axis === 'x' && r.inside && r.hit === 'action-label');
    if (!label || label.from <= x) throw new Error('missing panel label: ' + t.name);
    const inset = Array.from({ length: label.from - x }, (_, i) => [x + i, p[1]]);
    return [...inset, [x + w - 4, p[1]], p];
  }
  return [[x + 3, p[1]], [x + w - 4, p[1]], p];
}
