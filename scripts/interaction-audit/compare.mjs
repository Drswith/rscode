import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { flags, comparable, menuFlags } from './report.mjs';

const [before, after] = process.argv.slice(2);
if (!before || !after || path.resolve(before) === path.resolve(after))
  throw new Error('Usage: node compare.mjs <previous-report> <current-report>');

function load(dir) {
  const read = (name) => JSON.parse(fs.readFileSync(path.join(dir, name + '.json')));
  const { errors, scenes, counts } = read('summary');
  const rows = read('events');
  assert.deepEqual(errors, []);
  assert.equal(counts.points, counts.plannedPoints);
  assert.ok(rows.length && scenes.length);
  assert.equal(rows.length, counts.samples);
  const events = new Map(rows.map((r) => [r.scene + '-' + r.seq, r]));
  assert.equal(events.size, rows.length);
  return { events, scenes: scenes.map((s) => s.scene).sort(), counts };
}

const old = load(before);
const current = load(after);
assert.deepEqual(old.scenes, current.scenes);
assert.equal(old.events.size, current.events.size);
for (const scene of current.scenes) {
  const plan = (dir) => fs.readFileSync(path.join(dir, scene, 'baseline.json'));
  const trace = plan(after);
  assert.ok(plan(before).equals(trace), scene + ' has a different VS Code trace');
  // Geometry is also available in replay files from reports predating this metric.
  const boxes = new Map(
    (JSON.parse(trace).events || [])
      .filter((e) => ['base', 'context', 'release'].includes(e.phase) && e.state?.menus?.[0])
      .map((e) => [e.seq, e.state.menus[0].rect]),
  );
  if (!boxes.size) continue;
  for (const [dir, report] of [[before, old], [after, current]]) {
    const replay = JSON.parse(fs.readFileSync(path.join(dir, scene, 'replay.json')));
    for (const { seq, menu } of replay) {
      const box = boxes.get(seq);
      if (!box || !menu) continue;
      assert.ok([box, menu].every((b) => b.length === 4 && b.every(Number.isFinite)));
      report.events.get(scene + '-' + seq).menuDelta = menu.map((n, i) => Math.abs(n - box[i]));
    }
  }
}

const pairs = [];
for (const [id, r] of current.events) {
  const prev = old.events.get(id);
  assert.ok(prev && prev.key === r.key && prev.phase === r.phase, 'Mismatched event ' + id);
  if (comparable(prev) && comparable(r)) pairs.push([prev, r]);
}
const cell = (s) => '|' + s.join('|') + '|';
const total = (c) => c.issues + ' / ' + c.comparableOwners;
const link = (r) => (r ? '[查看](index.html#' + r.scene + '-' + r.seq + ')' : '');
const owners = (rows) => new Set(rows.filter((r) => r.rect).map((r) => r.key));
const output = [
  '# 工作台交互前后对比',
  '',
  '两次回放使用相同的 VS Code 轨迹。各自报警目标数 / 可比目标数为 ' +
    total(old.counts) +
    ' → ' +
    total(current.counts) +
    '。去重单位是场景内的 DOM 控件。',
  '',
  '以下两张表只统计两次均可比的事件，排除范围外及前置状态不一致的操作。报警消失仅代表该项未再触发。新报警可能来自新增的菜单或响应暴露了下一级差异。',
  '',
  '|信号（事件数）|之前|现在|消失|新增|当前示例|',
  '|---|---:|---:|---:|---:|---|',
];
function signalRow(pairs, label, hit) {
  const a = pairs.filter(([r]) => hit(r));
  const b = pairs.filter(([, r]) => hit(r));
  if (!a.length && !b.length) return;
  const added = b.filter(([r]) => !hit(r));
  output.push(
    cell([
      label,
      a.length,
      b.length,
      a.length - b.length + added.length,
      added.length,
      link((added.find(([, r]) => r.image) || b.find(([, r]) => r.image))?.[1]),
    ]),
  );
}
for (const [key, label] of Object.entries(flags)) {
  signalRow(pairs, label, (r) => r.issues.includes(key));
}
output.push(
  '',
  '|场景（目标数）|共同可比|之前报警|现在报警|消失|新增|当前示例|',
  '|---|---:|---:|---:|---:|---:|---|',
);
for (const scene of ['', ...current.scenes]) {
  const rows = pairs.filter(([, r]) => r.rect && (!scene || r.scene === scene));
  const all = owners(rows.map(([, r]) => r));
  const issues = (side) => owners(rows.map((p) => p[side]).filter((r) => r.issues.length));
  const a = issues(0),
    b = issues(1);
  const added = [...b].filter((key) => !a.has(key));
  const examples = rows.map(([, r]) => r).filter((r) => r.issues.length);
  output.push(
    cell([
      scene || '合计',
      all.size,
      a.size,
      b.size,
      a.size - b.size + added.length,
      added.length,
      link(examples.find((r) => !a.has(r.key) && r.image) || examples.find((r) => r.image) || examples[0]),
    ]),
  );
}
const common = owners(pairs.map(([, r]) => r));
for (const [label, report] of [
  ['新纳入', current],
  ['失去可比性', old],
]) {
  const extra = [...report.events.values()].filter((r) => r.rect && comparable(r) && !common.has(r.key));
  if (!extra.length) continue;
  output.push('', '### ' + label + '的目标', '');
  for (const [scene, rows] of Object.entries(Object.groupBy(extra, (r) => r.scene))) {
    const flagged = rows.filter((r) => r.issues.length);
    output.push(
      '- ' +
        scene +
        ' 共 ' +
        owners(rows).size +
        ' 个，其中 ' +
        owners(flagged).size +
        ' 个有报警。' +
        (report === current ? link(flagged.find((r) => r.image) || rows[0]) : ''),
    );
  }
}
const measured = pairs.filter(([a, b]) => a.menuDelta && b.menuDelta);
const menus = measured.filter(([, r]) => r.phase === 'context');
if (menus.length) {
  output.push('', '### 右键菜单几何', '',
    '仅比较基线和两轮回放都能测到的 ' + menus.length +
    ' 次右键主菜单。按整窗原始坐标统计，保留面板位置差异。同一事件可能有多项超过 1px。此表独立于上方的报警目标数。',
    '', '|误差超过 1px 的事件|之前|现在|消失|新增|当前示例|', '|---|---:|---:|---:|---:|---|');
  for (const [i, name] of ['左边缘', '上边缘', '宽度', '高度', '任一项'].entries()) {
    const miss = (r) => (i === 4 ? Math.max(...r.menuDelta) : r.menuDelta[i]) > 1;
    const a = menus.filter(([r]) => miss(r));
    const b = menus.filter(([, r]) => miss(r));
    const added = b.filter(([r]) => !miss(r));
    output.push(cell([name, a.length, b.length, a.length - b.length + added.length, added.length,
      link((added[0] || b[0])?.[1])]));
  }
  const union = (side) => owners([
    ...pairs.map((p) => p[side]).filter((r) => r.issues.length),
    ...measured.map((p) => p[side]).filter((r) => Math.max(...r.menuDelta) > 1),
  ]).size;
  output.push('', '在原口径上加入两轮都能测量的主菜单矩形，包含初始、右击和松手帧，报警目标为 ' +
    union(0) + ' → ' + union(1) + '。这组数字可直接对比，未纳入菜单行状态。');
}
const inspected = pairs.map(([, r]) => r).filter((r) => r.menuCheck);
if (inspected.length) {
  const original = owners(pairs.map(([, r]) => r).filter((r) => r.issues.length));
  const signals = (r) => Object.keys(menuFlags).some((k) => r.menuCheck[k].length);
  const flagged = owners(inspected.filter(signals));
  const additional = [...flagged].filter((key) => !original.has(key)).length;
  const rowFlags = owners(inspected.filter((r) =>
    Object.keys(menuFlags).some((k) => k !== 'geometry' && r.menuCheck[k].length)));
  const rowOnly = [...rowFlags].filter((key) => !original.has(key)).length;
  const matched = inspected.reduce((n, r) => n + r.menuCheck.matched, 0);
  output.push('', '### 当前菜单检查', '',
    '在两端都打开主菜单的 ' + inspected.length + ' 次可比事件中，匹配到 ' + matched +
    ' 对名称唯一的菜单项。逐项核对禁用、勾选和共同项的相对顺序。少项和多项按可见名称计算，含动态文字差异。每次事件可触发多项检查。', '',
    '菜单检查发现 ' + flagged.size + ' 个报警目标，其中 ' + additional +
    ' 个在原口径中没有报警。菜单项检查补充了 ' + rowOnly + ' 个，主菜单矩形超差再补充 ' + (additional - rowOnly) +
    ' 个。两个口径合并去重后有 ' + (original.size + additional) + ' 个。这里包含初始、右击和松手帧。', '',
    '|菜单检查|报警事件|去重目标|当前示例|', '|---|---:|---:|---|');
  for (const [k, label] of Object.entries(menuFlags)) {
    const hits = inspected.filter((r) => r.menuCheck[k].length);
    output.push(cell([label, hits.length, owners(hits).size, link(hits[0])]));
  }
}
const sharedMenus = pairs.filter(([a, b]) => a.menuCheck && b.menuCheck);
if (sharedMenus.length) {
  const newMenus = pairs.filter(([a, b]) => !a.menuCheck && b.menuCheck).length;
  const lostMenus = pairs.filter(([a, b]) => a.menuCheck && !b.menuCheck).length;
  output.push('', '### 同一事件的菜单变化', '',
    '两轮都可检查的菜单有 ' + sharedMenus.length + ' 次。另有 ' + newMenus +
    ' 次新获得、' + lostMenus + ' 次失去菜单行记录，均不计入下表。', '',
    '|菜单信号（事件数）|之前|现在|消失|新增|当前示例|', '|---|---:|---:|---:|---:|---|');
  for (const [key, label] of Object.entries(menuFlags)) {
    signalRow(sharedMenus, label, (r) => r.menuCheck[key].length > 0);
  }
}
if ([old, current].every(({ counts }) => Number.isInteger(counts.inclusiveIssues))) {
  const signals = (r) => r.issues.length || Object.keys(menuFlags).some((k) => r.menuCheck?.[k].length);
  const flagged = (side) => owners(pairs.map((p) => p[side]).filter(signals));
  const a = flagged(0), b = flagged(1);
  const added = [...b].filter((key) => !a.has(key));
  output.push('', '### 含菜单的报警目标', '',
    '各轮合计 ' + old.counts.inclusiveIssues + ' → ' + current.counts.inclusiveIssues +
    '。仅看共同可比事件，去重后 ' + a.size + ' → ' + b.size + '，消失 ' +
    (a.size - b.size + added.length) + '，新增 ' + added.length + '。');
  for (const key of added) {
    const r = pairs.find(([, row]) => row.key === key && signals(row))[1];
    output.push('- ' + r.scene + ' ' + key.replaceAll('|', '｜') + ' ' + link(r));
  }
}
// Compare exact RGB on unmasked 1280 × 800 frames independently of issue counts.
const images = pairs.filter(([a,b]) => a.image && b.image && a.rgb && b.rgb);
if (images.length) {
  output.push('', '### 整窗像素', '',
    '按两次均可比的配对截图统计。每帧保留全部 1280 × 800 像素。任何 RGB 通道变化都记作不同。平均通道绝对差取值为 0 至 255，包含字体、光标、动态文字及非目标区域。',
    '', '|帧集合|帧数|不同像素占比（前 → 后）|平均通道绝对差（前 → 后）|',
    '|---|---:|---:|---:|');
  const metric = (rows, side) => {
    const pixels = rows.length * 1280 * 800;
    const sum = (k) => rows.reduce((n, p) => n + p[side].rgb[k], 0);
    return [(100 * sum(0) / pixels).toFixed(3) + '%', (sum(1) / (pixels * 3)).toFixed(4)];
  };
  for (const [title, rows] of [
    ['全部可比截图', images],
    ['场景初始帧', images.filter(([, r]) => r.phase === 'base')],
    ['两次交互均未报警', images.filter(([a,b]) => !a.issues.length && !b.issues.length)],
  ]) {
    if (!rows.length) continue;
    const a = metric(rows, 0), b = metric(rows, 1);
    output.push(cell([title, rows.length, a[0] + ' → ' + b[0], a[1] + ' → ' + b[1]]));
  }
}
console.log(output.join('\n'));
