import fs from 'node:fs';
import path from 'node:path';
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
  geometry: '主菜单矩形偏差超过 1px',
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
    v.find !== r.find ||
    v.auxiliary !== r.auxiliary
  );
}
const observed = ['focused', 'scrollY', 'selectedText', 'hasAdded', 'groups', 'sidebarWidth'];
const observations = (state, baseline) => Object.fromEntries(
  observed.filter((k) => k in baseline).map((k) => [k, state[k]]),
);
const positionMismatch = (a, b) => a == null || b == null ? a !== b : Math.abs(a - b) > 1;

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
  if (e.phase === 'base' && mismatched(v, r)) found.push('uncertain');
  if (e.phase === 'base' || (e.phase === 'release' && v.panelSwitch !== undefined)) {
    if (v.panel && r.panel && v.panel.some((x, i) => Math.abs(x - r.panel[i]) > 1)) found.push('layout');
  }
  if (e.phase === 'context') {
    if (v.menus.length && !r.menu) found.push(r.contextDelta === 0 ? 'menu' : 'overlay');
    else if (!v.menus.length && r.menu) found.push('extraMenu');
  }
  if (['release', 'entry', 'restore', 'escape', 'modifier'].includes(e.phase)) {
    if (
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
  if (e.phase === 'dwell') {
    if (v.tip && !r.tooltip) found.push('tip');
    if (!v.tip && r.tooltip) found.push('extraTip');
    if (v.menus.length > 1 !== !!r.submenu) found.push('submenu');
    if (r.delta?.[0] > 0 && r.delta[1] === 0) found.push('paint');
  }
  if (e.phase === 'press' && r.delta?.[0] > 0 && r.delta[1] === 0) found.push('press');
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
    } else if (r.phase === 'dwell') {
      kind = '提示可见性';
      vs = !!r.vs.tip;
      rs = r.rs.tooltip;
    } else if (['center', 'child', 'seam', 'edge'].includes(r.phase) && cursor(r.vs.cursor)) {
      kind = '指针';
      vs = cursor(r.vs.cursor);
      rs = r.rs.cursor;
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

export function analyse(plan, replay) {
  const { scene, inventory, events, config } = plan;
  const rows = [],
    rs = new Map(replay.map((r) => [r.seq, r]));
  const byId = new Map(inventory.targets.map((t) => [t.owner, t]));
  let drift = false;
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
    const t = byId.get(e.owner);
    const name = title(t) || e.key || e.phase;
    const excluded = outside(name) || v.menus[0]?.items.some((i) => i.name === "Hide 'Ports'");
    const issues = excluded ? ['excluded'] : compare(e, r, drift);
    const inspectMenu = v.menus.length && r.menu && r.menuRows && comparable({ issues });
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
      menuCheck: inspectMenu ? menuCheck(v.menus[0].items, r.menuRows, v.menus[0].rect, r.menu) : undefined,
      observed: Object.keys(expected).length ? [expected, observations(r, v)] : undefined,
      vs: {
        cursor: v.cursor,
        tip: v.tip,
        focus: v.focus,
        selected: v.selected,
        notifications: v.notifications,
        menu: v.menus.map((m) => m.items.map((i) => i.name)),
        menuRows: inspectMenu ? v.menus[0].items : undefined,
        menuRect: inspectMenu ? v.menus[0].rect : undefined,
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
        menuRows: r.menuRows,
        menuRect: inspectMenu ? r.menu : undefined,
        side: r.side,
        tab: r.tab,
        tabs: r.tabs,
        quick: r.quick,
        find: r.find,
        aux: r.auxiliary,
      },
      delta: r.delta,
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
      const result = analyse(plan, read('replay'));
      for (const r of result.rows) {
        for (const image of [r.image, r.rsImage]) {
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
  fs.writeFileSync(
    path.join(out, 'data.js'),
    'const audit=' + JSON.stringify({ summary, rows, flags, menuFlags }) + ';',
  );
  fs.copyFileSync(new URL('./index.html', import.meta.url), path.join(out, 'index.html'));
  console.log(path.join(out, 'index.html'), summary.counts, errors);
}
