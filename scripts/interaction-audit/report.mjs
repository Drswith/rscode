import fs from 'node:fs';
import path from 'node:path';
import { checkListEvents, listDifference, listShift } from './states.mjs';
import { listScenes } from './scenes.mjs';
import { checkMenu, compareMenu, menuScenes } from './menu.mjs';
import { checkOverlayEvents } from './overlays.mjs';
import { writeJson } from '../ref-dump/common.mjs';

const short = (s) => (s || '').toLowerCase().replace(/[^a-z0-9]/g, '');
const side = (s) => (short(s).startsWith('runanddebug') ? 'debug' : short(s));
const file = (s) => s?.replace(/[^/\\]+[/\\]workspace[/\\]/, 'workspace/').slice(0, 90);
const title = (t) => t?.name?.split('\n')[0]?.slice(0, 70) || t?.kind || '';
export const flags = {
  region: '同一控件内响应分区不同',
  identical: '提示文字不同，RSCode 整帧相同',
  menu: '右击无画面变化',
  overlay: '右击有变化，弹层待核',
  extraMenu: '多出右键菜单',
  commands: '菜单命令缺项待核',
  listTarget: '相同坐标命中不同文件',
  menuClose: '离开父项后子菜单关闭时机不同',
  listWindow: '可见文件或行序不同',
  listShift: '列表滚动距离不同',
  menuDepth: '菜单展开层级不同',
  menuFocus: '菜单高亮行不同',
  tabContext: '面板标签右键菜单目标不符',
  tip: '缺少提示信号',
  extraTip: '多出提示信号',
  pointer: '指针形态不同',
  paint: '悬停区域未变色',
  popup: '弹层类型或开关不同',
  navigation: '视图或文件切换不同',
  layout: '面板位置不同',
  submenu: '子菜单展开不同',
  uncertain: '前置状态不同，需重放',
  excluded: '范围外，保留记录',
  press: '按下反馈待核',
  controls: '控件状态、输入值或选区不同',
  query: '快速打开输入内容不同',
  shortcutTitle: '选中的快捷键命令不同',
  scopeTab: '设置作用域不同',
  formatOnSave: '保存时格式化开关不同',
  recorder: '快捷键录制弹窗状态不同',
  maximized: '偏好窗口最大化状态不同',
  editorVisible: '编辑区可见性不同',
  terminalsCount: '终端会话数量不同',
  terminalSelection: '活动终端不同',
  panes: '可见终端分屏数量不同',
  problemTable: '问题面板显示模式不同',
  outputLocked: '输出自动滚动状态不同',
  consoleFind: '调试控制台查找框显示不同',
  pickerRows: '状态栏选择器可见选项不同',
  scroll: '滚动位置不同',
  selection: '选区状态不同',
  focus: '窗口失焦或恢复后界面不同',
  files: '动态文件可见性不同',
  arrangement: '侧栏宽度或分组不同',
};
// ADR-0011 § known menu omissions and the tunnel exclusion in the coverage ledger.
const outside = (name) => /^(Ports|Integrated Browser|Navigation Controls)$/.test(name);
export const comparable = (r) => !r.issues.some((i) => i === 'uncertain' || i === 'excluded');
// Only recent replays have the rendered menu entries. Keep these checks separate
// from the longitudinal signals based on visible accessibility labels.
export const menuFlags = {
  disabled: '菜单可用状态不同',
  checked: '菜单勾选不同',
  order: '共同菜单项顺序不同',
  missing: '实际菜单少项',
  extra: '实际菜单多项',
  geometry: '菜单矩形偏差超过 1px',
};

export function menuCheck(expected, actual, referenceRect, replayRect) {
  const key = (s) => s.trim().replace(/(…|\.{3})$/, '').replace(/\s+/g, ' ').toLowerCase();
  function index(items) {
    const m = new Map();
    for (const row of items) {
      if (outside(row.name)) continue;
      const id = key(row.name);
      if (id) m.set(id, m.has(id) ? null : row);
    }
    return m;
  }
  const a = index(expected), b = index(actual);
  const unique = (m, n) => [...m.keys()].filter((k) => m.get(k) && n.get(k));
  const common = unique(a, b), other = unique(b, a);
  const names = (ids) => ids.map((k) => a.get(k).name);
  const absent = (m, n) => [...m].filter(([k, row]) => row && !n.has(k)).map(([, row]) => row.name);
  const checked = (row) => row.checked === true || row.checked === 'true';
  return {
    matched: common.length,
    disabled: names(common.filter((k) => a.get(k).disabled !== b.get(k).disabled)),
    checked: names(common.filter((k) => checked(a.get(k)) !== checked(b.get(k)))),
    order: names(common.filter((k, i) => k !== other[i])),
    missing: absent(a, b),
    extra: absent(b, a),
    geometry: referenceRect && replayRect
      ? ['左边缘', '上边缘', '宽度', '高度'].flatMap((name, i) => {
          const delta = replayRect[i] - referenceRect[i];
          return Math.abs(delta) > 1 ? [name + ' ' + (delta > 0 ? '+' : '') + delta + 'px'] : [];
        }) : [],
  };
}

const cursor = (name) =>
  ({
    pointer: 'Pointer',
    text: 'Text',
    default: 'Default',
    'not-allowed': 'NotAllowed',
    'col-resize': 'ResizeColumn',
    'row-resize': 'ResizeRow',
  })[name];
function mismatched(v, r) {
  return (
    side(v.side) !== side(r.side) ||
    !!v.panel !== !!r.panel ||
    short(v.tab) !== short(r.tab) ||
    v.quick !== r.quick ||
    (v.query !== undefined && v.query !== r.query) ||
    v.find !== r.find ||
    v.auxiliary !== r.auxiliary
  );
}
const panelKeys = ['terminalsCount', 'terminalSelection', 'panes', 'problemTable', 'outputLocked', 'consoleFind'];
const observed = [...panelKeys, 'listRows', 'menuPath', 'controls', 'pickerRows', 'focused', 'scrollY', 'selectedText', 'hasAdded', 'groups', 'sidebarWidth',
  'preferences', 'recorder', 'maximized', 'editorVisible', 'activeFile', 'scopeTab', 'shortcutTitle', 'formatOnSave', 'query'];
const observations = (state, baseline) => Object.fromEntries(
  observed.filter((k) => k in baseline).map((k) => [k, state[k]]),
);
const positionMismatch = (a, b) => a == null || b == null ? a !== b : Math.abs(a - b) > 1;

export function tabMenuTarget(items) {
  return items?.map((i) => /^Hide '(.+)'$/.exec(i.name)?.[1]).find(Boolean);
}

export function compare(e, r, drift) {
  const v = e.state,
    found = [];
  if (drift) return ['uncertain'];
  if ('scrollY' in v && positionMismatch(v.scrollY, r.scrollY)) found.push('scroll');
  if ('selectedText' in v && v.selectedText !== r.selectedText) found.push('selection');
  if ('hasAdded' in v && v.hasAdded !== r.hasAdded) found.push('files');
  if ('focused' in v && (v.focused !== r.focused || v.quick !== r.quick || !!v.menus.length !== !!r.menu))
    found.push('focus');
  if (('groups' in v && v.groups !== r.groups) ||
      ('sidebarWidth' in v && positionMismatch(v.sidebarWidth, r.sidebarWidth))) found.push('arrangement');
  if (e.phase === 'entry' && v.query !== undefined && v.query !== r.query) found.push('query');
  if (e.phase === 'base' && mismatched(v, r)) found.push('uncertain');
  if (e.phase === 'base' || (e.phase === 'release' && v.panelSwitch !== undefined)) {
    if (v.panel && r.panel && v.panel.some((x, i) => Math.abs(x - r.panel[i]) > 1)) found.push('layout');
  }
  if (['context','restore','release'].includes(e.phase) && v.preferences &&
      'formatOnSave' in v && v.formatOnSave !== r.formatOnSave) found.push('formatOnSave');
  if (e.phase === 'context') {
    if ('quick' in v && v.quick !== r.quick) found.push('popup');
    if ('activeFile' in v && v.activeFile !== r.activeFile) found.push('navigation');
    if (v.menus.length && !r.menu) found.push(r.contextDelta === 0 ? 'menu' : 'overlay');
    else if (!v.menus.length && r.menu) found.push('extraMenu');
  }
  if (['release', 'entry', 'restore', 'escape', 'modifier', 'cancel', 'dismiss', 'backdrop'].includes(e.phase)) {
    if (e.phase === 'release' && v.preferences) {
      if (v.shortcutTitle && v.shortcutTitle !== r.shortcutTitle) found.push('shortcutTitle');
      if (v.scopeTab && v.scopeTab !== r.scopeTab) found.push('scopeTab');
    }
    if (v.pickerRows && r.quick && JSON.stringify(v.pickerRows) !== JSON.stringify(r.pickerRows))
      found.push('pickerRows');
    for (const key of [...panelKeys, 'recorder', 'maximized', 'editorVisible'])
      if (key in v && v[key] !== r[key]) found.push(key);
    if (
      ('preferences' in v && v.preferences !== r.preferences) ||
      v.quick !== r.quick ||
      !!v.menus.length !== !!r.menu ||
      (v.notifications !== undefined && v.notifications !== r.notifications)
    )
      found.push('popup');
    if (
      side(v.side) !== side(r.side) ||
      !!v.panel !== !!r.panel ||
      short(v.tab) !== short(r.tab) ||
      v.find !== r.find ||
      v.auxiliary !== r.auxiliary ||
      (v.tabs.length && r.tabs && r.groups === 1 && v.tabs.map(short).join() !== r.tabs.map(short).join())
    )
      found.push('navigation');
  }
  if (v.menus.length && r.menu && ['context', 'release', 'base'].includes(e.phase)) {
    const labels = new Set(r.items.map(short));
    if (v.menus[0].items.some((i) => !outside(i.name) && short(i.name) && !labels.has(short(i.name))))
      found.push('commands');
  }
  if (
    ['center', 'child', 'seam', 'edge'].includes(e.phase) &&
    cursor(v.cursor) &&
    cursor(v.cursor) !== r.cursor
  )
    found.push('pointer');
  // A picker can open under the pointer, or leave it over the original button.
  const pickerOpen = (e.phase === 'entry' || e.phase === 'release') && v.quick && r.quick;
  if (e.phase === 'dwell' || (pickerOpen && 'tip' in v && 'tooltip' in r)) {
    if (v.tip && !r.tooltip) found.push('tip');
    if (!v.tip && r.tooltip) found.push('extraTip');
  }
  if (e.phase === 'dwell') {
    if (v.menus.length > 1 !== !!r.submenu) found.push('submenu');
    if (r.delta?.[0] > 0 && r.delta[1] === 0) found.push('paint');
  }
  const pressed = r.pressDelta || r.delta;
  if (e.phase === 'press' && pressed?.[0] > 0 && pressed[1] === 0) found.push('press');
  return found;
}

// Within one DOM owner compare which positions give the same response. This
// also catches the inverse case: the file icon and the row should agree.
function insideOwner(r) {
  if (!r.rect || !comparable(r)) return false;
  const [x, y, w, h] = r.rect, [px, py] = r.point;
  return px >= x && py >= y && px < x + w && py < y + h;
}

export function regions(rows) {
  const groups = new Map();
  for (const r of rows) {
    if (!insideOwner(r)) continue;
    let kind, vs, rs;
    if (r.phase === 'context' && !r.issues.includes('overlay')) {
      kind = '菜单';
      vs = r.vs.menu[0]?.map(short).join();
      rs = r.rs.menu?.map(short).join();
    } else if (r.phase === 'menuHit' && r.observed) {
      kind = '菜单高亮';
      vs = JSON.stringify(r.observed[0].menuPath);
      rs = JSON.stringify(r.observed[1].menuPath);
    } else if (r.phase === 'dwell') {
      kind = '提示可见性';
      vs = !!r.vs.tip;
      rs = r.rs.tooltip;
    } else if (['center', 'child', 'seam', 'edge'].includes(r.phase) && cursor(r.vs.cursor)) {
      kind = '指针';
      vs = cursor(r.vs.cursor);
      rs = r.rs.cursor;
    } else if (r.phase === 'release' && r.observed?.[0].pickerRows) {
      kind = '选择器选项';
      vs = JSON.stringify(r.observed[0].pickerRows);
      rs = JSON.stringify(r.observed[1].pickerRows);
    } else if (r.phase === 'release' && r.observed?.[0].terminalSelection != null) {
      kind = '终端切换';
      vs = r.observed[0].terminalSelection;
      rs = r.observed[1].terminalSelection;
    } else if (r.scene === 'results' && r.phase === 'release' && r.observed?.[0].controls) {
      kind = '搜索选区';
      vs = r.observed[0].controls.selection;
      rs = r.observed[1].controls?.selection;
    } else if (r.scene === 'fileOpen' && r.phase === 'release') {
      kind = '打开文件';
      vs = r.vs.tabs.join();
      rs = r.rs.tabs?.join();
    } else continue;
    const k = r.key + kind;
    const group = groups.get(k) || [];
    const other = group.find((p) => (p.vs === vs) !== (p.rs === rs));
    if (other) {
      for (const [a, b] of [
        [r, other.r],
        [other.r, r],
      ])
        if (!a.peer) {
          a.peer = { kind, seq: b.seq, point: b.point };
          a.issues.push('region');
        }
    }
    group.push({ r, vs, rs });
    groups.set(k, group);
  }
}

// Rectangle labels can include text painted behind the popup. Repeat the same
// partition check with actual entries, keeping the original signals intact.
export function reviewMenus(rows) {
  const samples = rows.filter((r) => r.phase === 'context' && insideOwner(r) && !r.issues.includes('overlay'));
  const incomplete = new Set(samples.filter((r) => r.rs.menu && !r.rs.menuRows?.length).map((r) => r.key));
  const counts = { retained: 0, labelOnly: 0, rowOnly: 0, unverified: 0, reviewed: 0, skipped: 0 };
  const copies = [];
  for (const r of samples) {
    if (incomplete.has(r.key)) {
      counts.skipped++;
      if (r.peer) {
        r.menuReview = 'unverified';
        counts.unverified++;
      }
      continue;
    }
    counts.reviewed++;
    copies.push({ ...r, original: r, issues: [], peer: undefined,
      rs: { menu: r.rs.menu && r.rs.menuRows.map((item) => item.name) } });
  }
  regions(copies);
  for (const { original, peer } of copies) {
    if (!original.peer && !peer) continue;
    original.menuReview = peer ? (original.peer ? 'retained' : 'rowOnly') : 'labelOnly';
    original.menuPeer = peer;
    counts[original.menuReview]++;
  }
  return counts;
}

// A partition discrepancy needs both samples. Don't blame the earlier point
// before the second response has even been observed.
export function firstDifferences(rows) {
  const owners = new Map(), transitions = new Map();
  for (const r of rows) {
    if (!comparable(r)) continue;
    const { scene, seq, phase, key, point } = r;
    const signals = r.issues.filter((k) => k !== 'region' && k !== 'identical');
    for (const k of Object.keys(menuFlags)) {
      if (r.menuCheck?.[k]?.length) signals.push('menu.' + k);
    }
    const direct = signals.length;
    if (r.issues.includes('region')) {
      signals.push('region.' + (r.menuReview === 'labelOnly' ? '仅菜单标签' : r.peer.kind));
    }
    if (r.issues.includes('identical')) signals.push('identical');
    if (!signals.length) continue;

    const observed = direct ? seq : Math.min(
      ...[r.peer, r.twin].filter(Boolean).map((other) => Math.max(seq, other.seq)),
    );
    const first = { scene, seq, phase, key, point, observed, signals };
    if (r.peer) first.peer = r.peer.seq;
    if (r.twin) first.twin = r.twin.seq;
    if (r.menuReview) first.menuReview = r.menuReview;
    // Events without a DOM owner (scroll sequences, focus, panel transitions)
    // belong to the scene, never to the control denominator.
    const index = r.rect ? owners : transitions;
    const id = r.rect ? key : scene;
    const old = index.get(id);
    if (!old || observed < old.observed ||
        (observed === old.observed && seq === observed && old.seq !== observed)) {
      index.set(id, first);
    }
  }
  const group = (index) => Object.entries(Object.groupBy([...index.values()], (x) => x.signals[0]))
    .map(([signal, evidence]) => ({
      signal, count: evidence.length, scenes: new Set(evidence.map((x) => x.scene)).size, evidence,
    }))
    .sort((a, b) => b.count - a.count || a.signal.localeCompare(b.signal, 'en'));
  return { owners: group(owners), transitions: group(transitions) };
}

export function rankReport(rank, counts) {
  const lines = [
    '# 交互首次偏离', '',
    `共 ${counts.comparableOwners} 个可比控件，其中 ${counts.inclusiveIssues} 个有差异。每个场景内的 DOM 控件只计首次可比报警，包含实际菜单行检查。像素数不参与排序。`,
    '同帧多项按原检查顺序分组，完整信号和落点见 [全部证据](first-differences.json)。分组反映首次观测，不确认因果。仅菜单标签指实际菜单行没有复现分区差异。',
  ];
  for (const [name, groups] of [['控件', rank.owners], ['无控件的状态序列', rank.transitions]]) {
    lines.push('', '## ' + name, '', '|首次信号|数量|场景数|首例及对照点|', '|---|---:|---:|---|');
    for (const { signal, count, scenes, evidence } of groups) {
      const label = flags[signal] || menuFlags[signal.slice(5)] || signal.replace('region.', '分区 · ');
      const { scene, seq, peer, twin, phase } = evidence[0];
      const links = [seq, peer, twin].filter((n) => n != null)
        .map((n) => `[${scene} #${n}](index.html#${scene}-${n})`).join(' · ');
      lines.push(`|${label}|${count}|${scenes}|${phase} · ${links}|`);
    }
  }
  return lines.join('\n') + '\n';
}

// The PNG encoder is deterministic. Equal bytes prove the entire rendered
// response was the same, even for custom hovers with no tooltip registration.
export function identicalHovers(rows, image) {
  const groups = new Map();
  for (const r of rows) {
    if (r.phase !== 'dwell' || !r.vs.tip || !r.rsImage || !comparable(r)) continue;
    const data = image(r.rsImage);
    const bucket = groups.get(data.length) || [];
    let group = bucket.find((g) => g.data.equals(data));
    if (!group) {
      group = { data, frames: [] };
      bucket.push(group);
      groups.set(data.length, bucket);
    }
    group.frames.push(r);
  }
  let count = 0;
  for (const bucket of groups.values())
    for (const { frames } of bucket) {
      if (new Set(frames.map((f) => f.vs.tip)).size < 2) continue;
      count++;
      for (const f of frames) {
        const other = frames.find((v) => v.vs.tip !== f.vs.tip);
        f.twin = { seq: other.seq, point: other.point };
        f.issues.push('identical');
      }
    }
  return count;
}

// Count a persistent mismatch once. Keep the complete before/after values in
// the trace, and flag a different control changing on the replay side too.
export function controlChanges(previous, expected, actual) {
  const changed = [], missing = [];
  for (const [key, value] of Object.entries(expected)) {
    if (actual?.[key] == null) missing.push(key);
    else if (value !== actual[key] &&
        (!previous || previous[0]?.[key] !== value || previous[1]?.[key] !== actual[key])) changed.push(key);
  }
  return { changed, missing };
}

export function analyse(plan, replay, relative = {}) {
  const { scene, inventory, events, config } = plan;
  const rows = [],
    rs = new Map(replay.map((r) => [r.seq, r]));
  const byId = new Map(inventory.targets.map((t) => [t.owner, t]));
  let drift = false, obscured = false;
  let toggle, previous, lists, keyboardParent;
  const list = Object.hasOwn(listScenes, scene);
  const menu = menuScenes.includes(scene);
  const activity = new Map();
  for (const e of events) {
    if (!e.state) continue;
    const r = rs.get(e.seq);
    if (!r) throw new Error(scene + ' missing frame ' + e.seq);
    if (!!e.image !== !!r.image) throw new Error(scene + ' missing image pair ' + e.seq);
    const v = e.state;
    if (e.phase === 'base') {
      drift =
        mismatched(v, r) ||
        !!v.menus.length !== !!r.menu ||
        (v.notifications !== undefined && v.notifications !== r.notifications) ||
        (['settings', 'keys'].includes(scene) && !r.modal) ||
        (scene === 'multi' && r.terminals < 2) ||
        (scene === 'splitTerminal' && r.panes < 2) ||
        (scene === 'splitEditor' && r.groups < 2);
    }
    if (e.phase === 'ready') {
      obscured = mismatched(v, r) || !!v.menus.length !== !!r.menu ||
        [...panelKeys, 'notifications', 'preferences', 'recorder', 'maximized', 'editorVisible']
          .some((key) => key in v && v[key] !== r[key]);
    }
    const t = byId.get(e.owner);
    if (e.phase === 'ready' && ['problems', 'output'].includes(scene))
      toggle = { owner: e.owner, label: v.label };
    if (scene === 'activitySwitch' && e.phase === 'center') activity.set(e.owner, v.label);
    const name = (toggle?.owner === e.owner && toggle?.label) ||
      activity.get(e.owner) || title(t) || e.key || e.phase;
    if (e.phase === 'release') toggle = undefined;
    const excluded = outside(name) || v.menus[0]?.items.some((i) => i.name === "Hide 'Ports'");
    if (menu && ['menuReopen', 'menuHit', 'submenuOpen'].includes(e.phase)) obscured = false;
    const issues = excluded ? ['excluded'] : compare(e, r, drift || obscured);
    if (scene === 'panelSwitch' && e.phase === 'context' && comparable({ issues })) {
      const target = tabMenuTarget(v.menus[0]?.items);
      if (target && target !== tabMenuTarget(r.menuRows)) issues.push('tabContext');
    }
    if (menu && (['menuHit', 'menuKey', 'submenuOpen', 'menuReopen', 'ready', 'press'].includes(e.phase) ||
        (e.phase === 'dwell' && t?.parent != null))) {
      if (e.phase === 'menuKey' && e.key === 'ArrowRight')
        keyboardParent = compareMenu(e, r, {parent: e.owner}) === 'uncertain' ? e.owner : undefined;
      const lost = e.phase === 'menuKey' && e.key !== 'ArrowRight' && keyboardParent === e.owner;
      const signal = lost ? 'uncertain' : compareMenu(e, r, t);
      if (signal === 'uncertain' && !excluded) issues.splice(0, issues.length, signal);
      else if (signal && comparable({ issues })) issues.push(signal);
      if (e.phase === 'ready' && signal) obscured = true;
      if (e.phase === 'menuKey' && e.key === 'ArrowLeft') keyboardParent = undefined;
    }
    if (menu && e.phase === 'dwell' && t?.parent == null && comparable({issues})) {
      const overParent = inventory.targets.some(target => target.parent == null && !target.disabled &&
        target.kind.includes('monaco-submenu-item') && insideOwner({point:e.point, rect:target.rect, issues:[]}));
      if (issues.includes('submenu') && !overParent) issues[issues.indexOf('submenu')] = 'menuClose';
      if (overParent && v.menus.length > 1 && r.submenu && r.submenuParent !== v.menuPath[0])
        issues.push('menuFocus');
    }
    const projected = relative[e.seq];
    if (projected && !projected.reason)
      projected.signal = compareMenu(e, projected, t);
    let movement, listHit, boundary;
    if (list && ['child','dwell','context','ready'].includes(e.phase)) {
      listHit = [v,r].map(view => view.listRows.find(([,y]) => Math.abs(y - e.point[1]) < t.rect[3]/2)?.[0]);
      if (listHit[0] !== listHit[1] && !excluded) {
        issues.splice(0, issues.length, e.phase === 'child' || e.phase === 'ready' ? 'listTarget' : 'uncertain');
        if (e.phase === 'ready') obscured = true;
      }
    }
    if (list && e.phase === 'returnList') {
      obscured = !!r.menu;
      if (obscured) issues.push('popup');
    }
    if (list && ['base', 'scroll', 'release'].includes(e.phase)) {
      const current = [v.listRows, r.listRows];
      if (e.phase === 'scroll') movement = current.map((rows,i) => listShift(lists[i], rows));
      if (comparable({ issues })) {
        const signal = listDifference(...current, r.listClip);
        if (signal === 'listWindow') issues.push(signal);
        if (signal === 'listEdge') boundary = true;
        if (movement?.every(Number.isFinite) && positionMismatch(...movement)) issues.push('listShift');
        if (e.phase === 'release' && v.activeFile?.includes('probe-row-') &&
            !r.activeFile?.includes(v.activeFile.match(/probe-row-\d{3}\.txt/)?.[0]) &&
            !issues.includes('navigation')) issues.push('navigation');
      }
      lists = current;
    }
    let changed, missing;
    if (v.controls && ['base', 'ready', 'release', 'restore', 'typed'].includes(e.phase)) {
      if (e.phase !== 'ready' && comparable({ issues })) {
        ({ changed, missing } = controlChanges(previous, v.controls, r.controls));
        if (changed.length) issues.push('controls');
      }
      previous = [v.controls, r.controls];
    }
    const inspectMenu = v.menus.length && r.menu && r.menuRows && comparable({ issues }) &&
      (!menu || ['base','context'].includes(e.phase));
    const childMenu = e.phase === 'submenuOpen' && !issues.length && r.submenuRows &&
      v.menus[1] && menuCheck(v.menus[1].items, r.submenuRows, v.menus[1].rect, r.submenu);
    const expected = observations(v, v);
    const key = [scene, e.owner ?? 'event-' + e.seq];
    rows.push({
      scene,
      seq: e.seq,
      phase: e.phase,
      point: e.point,
      rsPoint: r.point,
      target: file(name),
      key: key.join('/'),
      zone: t?.zone,
      rect: t?.rect,
      issues,
      image: e.image,
      rsImage: r.image,
      hit: v.hit,
      input: e.key || undefined,
      wheel: e.wheel,
      logicalScroll: r.scrollInput,
      rgb: r.rgb,
      relative: projected,
      listShift: movement,
      listHit,
      listEdge: boundary,
      listClip: r.listClip,
      menuLevel: childMenu ? 2 : inspectMenu ? 1 : undefined,
      menuCheck: childMenu || (inspectMenu ? menuCheck(v.menus[0].items, r.menuRows, v.menus[0].rect, r.menu) : undefined),
      controlDiff: changed?.length ? changed : undefined,
      unobserved: missing?.length ? missing : undefined,
      observed: Object.keys(expected).length ? [expected, observations(r, v)] : undefined,
      vs: {
        cursor: v.cursor,
        tip: v.tip,
        focus: v.focus,
        selected: v.selected,
        notifications: v.notifications,
        menu: v.menus.map((m) => m.items.map((i) => i.name)),
        menuRows: childMenu ? v.menus[1].items : inspectMenu ? v.menus[0].items : undefined,
        menuRect: childMenu ? v.menus[1].rect : inspectMenu ? v.menus[0].rect : undefined,
        side: v.side,
        panel: v.panel,
        tab: v.tab,
        tabs: v.tabs,
        quick: v.quick,
        find: v.find,
        aux: v.auxiliary,
      },
      rs: {
        cursor: r.cursor,
        tooltip: r.tooltip,
        contextDelta: r.contextDelta,
        notifications: r.notifications,
        modal: r.modal,
        terminalSessions: r.terminals,
        terminalPanes: r.panes,
        panel: r.panel,
        menu: r.menu ? r.items : null,
        menuRows: childMenu ? r.submenuRows : r.menuRows,
        menuRect: childMenu ? r.submenu : inspectMenu ? r.menu : undefined,
        side: r.side,
        tab: r.tab,
        tabs: r.tabs,
        quick: r.quick,
        find: r.find,
        aux: r.auxiliary,
      },
      delta: r.delta,
      pressDelta: r.pressDelta,
    });
  }
  regions(rows);
  const tested = new Set(rows.filter((z) => z.rect).map((z) => z.key));
  const reached = new Set(plan.reached?.map((s) => s.seq));
  const transitions = scene.startsWith('state') ? rows.filter((r) => reached.has(r.seq)) : [];
  if (scene.startsWith('state') && (!transitions.length || transitions.length !== plan.reached.length)) {
    throw new Error(scene + ' missing state transitions');
  }
  const stats = {
    scene,
    version: plan.meta.vscode_version,
    config,
    targets: inventory.targets.length,
    transient: inventory.targets.filter((t) => t.reveal).length,
    blocked: inventory.blocked.length,
    plannedPoints: plan.distinctPoints,
    owners: tested.size,
    points: new Set(rows.filter((z) => z.rect || reached.has(z.seq)).map((z) => z.point.join())).size,
    runs: inventory.targets.reduce((a, t) => a + t.runs.length, 0),
    samples: rows.length,
    images: rows.filter((r) => r.image).length,
    stop: plan.stop,
    moved: plan.moved?.length,
    listEdges: list ? rows.filter(r => r.listEdge).length : undefined,
    listCoverage: list ? checkListEvents(scene, rows) : undefined,
    menuTraversal: config?.limit ? undefined : checkMenu(scene, inventory.targets, rows),
    pairedPresses: rows.some((r) => r.phase === 'ready')
      ? checkOverlayEvents(rows, inventory.targets, scene, config) : undefined,
    unclassified: plan.unclassified,
    drift,
    reached: plan.reached?.length,
    stateSteps: transitions.length,
    stateComparable: transitions.filter(comparable).length,
    stateDifferences: transitions.filter((r) => comparable(r) && r.issues.length).length,
  };
  return { stats, rows };
}

export function report(out, names) {
  const rows = [],
    scenes = [],
    errors = [];
  for (const scene of names) {
    const read = (n) => JSON.parse(fs.readFileSync(path.join(out, scene, n + '.json')));
    try {
      const plan = read('baseline');
      if (plan.error) throw new Error(plan.error);
      const extra = plan.events.some(e => e.phase === 'submenuOpen') ? read('relative') : undefined;
      const replay = read('replay');
      if (plan.initialSize && replay.some((r) => r.startupViewport?.length !== 2 ||
          r.startupViewport.some((v, i) => v !== plan.initialSize[i])))
        throw new Error('replay did not start at the measured viewport');
      const result = analyse(plan, replay, extra);
      for (const r of result.rows) {
        for (const image of [r.image, r.rsImage, r.relative?.image]) {
          if (image && !fs.existsSync(path.join(out, scene, image)))
            throw new Error('missing screenshot ' + image);
        }
      }
      result.stats.identicalGroups = identicalHovers(result.rows, (image) =>
        fs.readFileSync(path.join(out, scene, image)),
      );
      scenes.push(result.stats);
      rows.push(...result.rows);
    } catch (e) {
      errors.push({ scene, message: e.message });
    }
  }
  const total = (k) => scenes.reduce((a, s) => a + s[k], 0);
  const menuRows = rows.filter((r) => r.menuCheck);
  const groups = (rows) => new Set(rows.map((r) => r.key)).size;
  const byIssue = Object.fromEntries(
    Object.keys(flags).map((tag) => {
      const set = rows.filter((r) => r.issues.includes(tag));
      return [tag, { events: set.length, owners: groups(set) }];
    }),
  );
  const summary = {
    scenes,
    errors,
    counts: {
      scenes: scenes.length,
      targets: total('targets'),
      transient: total('transient'),
      blocked: total('blocked'),
      owners: total('owners'),
      points: total('points'),
      plannedPoints: total('plannedPoints'),
      samples: rows.length,
      images: total('images'),
      stateSteps: total('stateSteps'),
      stateComparable: total('stateComparable'),
      stateDifferences: total('stateDifferences'),
      unobserved: [...new Set(rows.flatMap((r) => (r.unobserved || []).map((k) => r.scene + '/' + k)))].sort(),
      inspectedMenus: menuRows.length,
      menuReview: reviewMenus(rows),
      inclusiveIssues: groups(rows.filter((r) => r.rect && comparable(r) &&
        (r.issues.length || Object.keys(menuFlags).some((k) => r.menuCheck?.[k].length)))),
      matchedMenuEntries: menuRows.reduce((n, r) => n + r.menuCheck.matched, 0),
      byMenu: Object.fromEntries(Object.keys(menuFlags).map((k) => [
        k, menuRows.filter((r) => r.menuCheck[k].length).length,
      ])),
      comparableOwners: groups(rows.filter((r) => r.rect && comparable(r))),
      issues: groups(rows.filter((r) => r.rect && comparable(r) && r.issues.length)),
      identicalGroups: total('identicalGroups'),
      actions: Object.fromEntries(
        Object.entries(Object.groupBy(rows, (r) => r.phase)).map(([k, v]) => [k, v.length]),
      ),
      contextWithMenu: rows.filter((r) => r.phase === 'context' && r.vs.menu.length && comparable(r)).length,
      contextNoChangePoints: new Set(
        rows.filter((r) => r.issues.includes('menu')).map((r) => [r.scene, ...r.point].join()),
      ).size,
      contextNoChangeScenes: new Set(rows.filter((r) => r.issues.includes('menu')).map((r) => r.scene)).size,
      byIssue,
    },
  };
  if (errors.length || !rows.length) process.exitCode = 1;
  writeJson(path.join(out, 'summary.json'), summary);
  writeJson(path.join(out, 'events.json'), rows);
  const rank = firstDifferences(rows);
  if (rank.owners.reduce((total, g) => total + g.count, 0) !== summary.counts.inclusiveIssues)
    throw new Error('first differences do not cover all flagged owners');
  writeJson(path.join(out, 'first-differences.json'), rank);
  fs.writeFileSync(path.join(out, 'first-differences.md'), rankReport(rank, summary.counts));
  fs.writeFileSync(
    path.join(out, 'data.js'),
    'const audit=' + JSON.stringify({ summary, rows, flags, menuFlags }) + ';',
  );
  fs.copyFileSync(new URL('./index.html', import.meta.url), path.join(out, 'index.html'));
  console.log(path.join(out, 'index.html'), summary.counts, errors);
}

// Count sampled actions, independently of whether an interaction matched.
export function actionCoverage(events) {
  const groups = Object.groupBy(events.filter((r) => r.hit && insideOwner(r)), (r) => r.key);
  const owners = Object.values(groups).map((rows) => {
    const has = (phase) => rows.some((r) => r.phase === phase);
    const multi = (filter) => new Set(rows.filter(filter).map((r) => r.point.join())).size >= 2;
    const hover = multi((r) => r.phase === 'dwell') ||
      multi((r) => ['center','edge','child','seam','menuHit'].includes(r.phase) && cursor(r.vs.cursor));
    const press = has('press'), release = has('release'), context = has('context');
    return {
      zone: rows[0].zone, hover, press, release, context, all: hover && press && release && context,
      missing: rows.some((r) => r.phase === 'context' && r.issues.includes('menu')),
    };
  });
  const counts = (group) => [group.length, ...['hover','press','release','context','all','missing']
    .map((k) => group.filter((row) => row[k]).length)];
  const byZone = Object.groupBy(owners, (o) => o.zone);
  return [...Object.keys(byZone).sort().map((z) => [z,...counts(byZone[z])]), ['total',...counts(owners)]];
}
