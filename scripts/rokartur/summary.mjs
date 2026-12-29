// The coverage gate requires every layer. Strict mode additionally requires parity.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import path from 'node:path';
import { REPO_ROOT } from '../ref-dump/common.mjs';
import { actionCoverage } from '../interaction-audit/report.mjs';
import { revision } from './cases.mjs';
import { verify } from './corner-check.mjs';
import { coveragePage, regionPage } from './view.mjs';
import { verifyAreas, areaSummary, names } from './regions.mjs';
import { panelScenes } from '../interaction-audit/panel.mjs';
import { menuScenes } from '../interaction-audit/menu.mjs';
import { listSize } from '../interaction-audit/states.mjs';
import { listScenes, navigation, scenes as sweepScenes } from '../interaction-audit/scenes.mjs';

export function reproduce(run, filter) {
  const end = run.command.indexOf('--');
  assert(end > 0 && run.command[0] === 'cargo' && run.command[1] === 'test');
  assert.match(filter, /^\w+(?:::\w+)*$/);
  return [...run.command.slice(0, end), '--', '--exact', filter, '--include-ignored', '--nocapture'].join(' ');
}

function outcomes(run) {
  return [...run.passed, ...Object.keys(run.known), ...Object.keys(run.unexpected || {})];
}

export function frameTimeRows(run) {
  assert(run.command.includes('--release'), 'frame times require a release build');
  const checks = new Set(outcomes(run));
  assert.equal(checks.size, 12);
  assert.deepEqual(Object.keys(run.samples).sort(), [...checks].sort());
  return Object.entries(run.samples).map(([name, sample]) => {
    assert.equal(sample.frames, 600);
    const distance = sample.distance + (name.startsWith('settings') ? ' 项' : ' px') + ' (> ' + sample.minimum + ')';
    assert.equal(sample.ms.length, 4);
    return [name.replace(/_frame_time$/, ''), distance, ...sample.ms, run.known[name] || (Object.hasOwn(run.unexpected || {}, name) ? '新失败' : '通过')];
  });
}

export function probeBreakdown(results) {
  return ['dark', 'light', 'hc', 'hclight'].map((theme) => {
    const cases = results.filter((c) => c.id.endsWith('/' + theme));
    const shots = cases.flatMap((c) => c.shots).filter((t) => t.fields);
    const mid = Math.floor(shots.length / 2);
    const sorted = shots.map((t) => t.percent).sort((a, b) => a - b);
    const median = shots.length ? ((sorted[mid] + sorted[Math.floor((shots.length - 1)/2)]) / 2).toFixed(3) + '%' : '—';
    const leaving = shots.filter((t) => t.name.endsWith('-leaving') && t.fields.tooltip).length;
    const focus = shots.filter((t) => t.fields['menu.focus']).length;
    const state = shots.filter((t) => Object.keys(t.fields).some((k) => k !== 'hoverMs')).length;
    return [theme, shots.length, state, leaving, focus, median];
  });
}

export function sweepPixels(events, expected) {
  const frames = events.filter((e) => e.image);
  assert(frames.length === expected && expected > 0, 'missing sweep images');
  const pixels = 1280 * 800;
  let changed = 0, framesChanged = 0;
  for (const { rsImage, rgb } of frames) {
    assert(rsImage && rgb?.length === 2 && rgb.every(Number.isSafeInteger), 'missing sweep RGB');
    const [count, delta] = rgb;
    assert(count >= 0 && count <= pixels && count <= delta && delta <= count * 765, 'invalid sweep RGB');
    changed += count;
    if (count) framesChanged++;
  }
  return [framesChanged, (100 * changed / (frames.length * pixels)).toFixed(2)];
}

export function checkSweep({ counts: c, scenes, errors }) {
  assert.equal(scenes.length, 55, 'incomplete positional sweep');
  assert.deepEqual(scenes.map((s) => s.scene).sort(), Object.keys(sweepScenes).sort());
  assert.equal(errors.length, 0);
  for (const metric of ['points', 'plannedPoints', 'images', 'samples'])
    assert.equal(c[metric], scenes.reduce((n, s) => n + s[metric], 0), metric);
  for (const s of scenes) {
    assert(!s.stop, 'stopped early: ' + s.scene);
    assert.equal(s.version, '1.151.1');
    assert.equal(s.config.limit, 0, 'partial sweep: ' + s.scene);
    assert(s.points > 0 && s.images > 0 && s.samples >= s.points, s.scene);
    assert.equal(s.points, s.plannedPoints, s.scene);
    if (menuScenes.includes(s.scene)) {
      assert(s.menuTraversal?.roots > 0, 'missing menu actions: ' + s.scene);
      if (s.scene !== 'treeMenu') {
        assert(s.menuTraversal.nested > 0, 'missing submenu: ' + s.scene);
        assert(Number.isInteger(s.menuTraversal.projected), 'missing independent row probes');
      }
    }
    if (Object.hasOwn(listScenes, s.scene)) {
      const result = s.listCoverage;
      assert(result?.visited[0] === listSize && result.ticks > 0 && result.dwell >= 6, 'incomplete long list: ' + s.scene);
    }
    if ([...Object.keys(listScenes), ...navigation, ...panelScenes, 'auxiliary', 'notifications', 'quickOpen', 'palette', 'customize', 'tabsMenu',
        'treeMenu', 'manage', 'profiles', 'settings', 'keys'].includes(s.scene)) {
      assert(s.pairedPresses > 0, 'missing pressed-state comparison: ' + s.scene);
      assert(!s.moved, 'overlay target moved before capture: ' + s.scene);
    }
  }
  return c;
}
if (import.meta.main) {
  const root = path.join(REPO_ROOT, 'target/rokartur');
  const load = (file) => JSON.parse(readFileSync(path.resolve(root, file), 'utf8'));
  const { summary: frames, results: runs } = load(path.join(process.env.PAIR_OUT || 'runs', 'report.json'));
  const { summary: reference, results: refCases } = load('reference/report.json');
  const { summary: debug } = load('debug-hits/report.json');
  const behavior = load('behavior.json');
  const areas = load('regions.json');
  verifyAreas(areas, {runs, reference: refCases});
  const areaRows = areaSummary(areas);
  const registry = load('registry/summary.json');
  const processItem = (menus) => menus.find((m) => m.label === 'Help')?.submenu.find((m) => m.label === 'Open Process Explorer');
  assert(processItem(load('registry/vs.json').native), 'missing reference Process Explorer item');
  const processMenu = processItem(load('registry/rs.json').menus);
  const inputs = load('registry/inputs.json');
  for (const source of [frames, reference, debug, behavior, inputs]) assert.equal(source.revision, revision);
  for (const source of [frames, reference, debug]) assert.equal(source.scale, 2);
  assert.equal(reference.probes, true);
  const corners = verify(load('corners/summary.json')).length;
  const ax = existsSync(path.join(root, 'a11y/summary.json')) ? load('a11y/summary.json') : null;
  assert.equal(registry.version, '1.151.1');
  if (ax) {
    assert.equal(ax.version, registry.version);
    assert.equal(ax.revision, revision);
  }
  const inventory = load(path.join(process.env.SWEEP_OUT || 'interaction', 'summary.json'));
  const sweep = checkSweep(inventory);
  const drift = inventory.scenes.filter((s) => s.drift).map((s) => s.scene);
  const events = load(path.join(process.env.SWEEP_OUT || 'interaction', 'events.json'));
  assert.equal(events.length, sweep.samples);
  const [rgbFrames, rgbRate] = sweepPixels(events, sweep.images);
  const sampling = actionCoverage(events).map(([id,...row]) => [id === 'total' ? '合计' : names[id] || id, ...row]);
  writeFileSync(path.join(root,'regions.html'), regionPage(areas, names, areaRows, events, sampling));
  const { internal = 0, direct = 0, partial = 0, probe = 0, unmapped = 0, excluded = 0 } = behavior.totals;
  const suites = Object.values(behavior.runs);
  const tests = Object.values(behavior.cases).flatMap((c) => c.evidence);
  const expected = new Set(tests.map((t) => t.target + '/' + t.filter));
  const seen = Object.entries(behavior.runs).flatMap(([name, r]) =>
    outcomes(r).map((t) => name + '/' + t));
  assert.deepEqual([...expected].sort(), seen.sort(), 'incomplete behavior runs');
  assert(suites.length);
  const unexpected = suites.reduce((n, r) => n + Object.keys(r.unexpected || {}).length, 0);
  const suiteErrors = suites.some((run) => run.errors.length);
  const countKind = (kind) => Object.values(behavior.cases).filter((c) => c.kind === kind).length;
  const ui = countKind('ui'), mixed = countKind('mixed');
  assert.equal(ui + mixed + internal + excluded, 2737);
  assert.equal(ui + mixed, direct + partial + probe + unmapped);
  assert.equal(internal, countKind('internal'));
  const gaps = Object.values(behavior.cases).filter((c) => c.scope === 'unmapped' && c.gap).length;
  const known = suites.reduce((n, run) => n + Object.keys(run.known).length, 0);
  const { functions, commands, common, settings, wired } = inputs.stats;
  const rows = [
    ['配对截图', `${frames.measured} / ${frames.planned} 帧，${frames.errors} 组执行错误`],
    ['未配对', `${frames.excluded} 组范围外（${frames.excludedFrames} 帧），${frames.blocked} 组环境阻塞（${frames.blockedFrames} 帧），${frames.unavailable} 帧缺少次窗口`],
    ['次窗口', `${frames.referenceOnly} 帧只有 VS Code 截图，${frames.unavailable - frames.referenceOnly} 帧双端缺失。对 ${frames.windowCases} 组主窗口按键、释放及等待，观察到 ${frames.openRequests} 次 cpui UI 开窗请求`],
    ['前置条件', `${frames.requirements} 组有环境或输入限制，${frames.preconditions} 帧未达到已检查的参考状态`],
    ['截图差异', `${frames.stateDifferences} 帧存在状态或时序信号，${frames.pixelDifferences} 帧存在非抗锯齿像素差异`],
    ['2× 窗口结构', `${frames.dom} / 169 个窗口保留 DOM 布局、圆角、边框与主题变量`],
    ['四主题悬停和右键', `${reference.measured} / ${reference.planned} 帧，${reference.errors} 组执行错误，${reference.stateDifferences} 帧有状态或时序信号（仅计时值不同 ${reference.timingOnly} 帧），${reference.pixelDifferences} 帧有像素差异`],
    ['按控件位置复测调试交互', `${debug.measured} / ${debug.planned} 帧，${debug.errors} 组执行错误，${debug.preconditions} 帧未命中参考目标，${debug.stateDifferences} 帧有状态差异，${debug.pixelDifferences} 帧有像素差异。与原坐标单独计数`],
    ['剔除前置未满足和环境受限的场景后', `${frames.withoutCaveats} 帧中 ${frames.withoutCaveatsStateDifferences} 帧检出状态或时序差异`],
    ['操作链的首次状态差异', `${frames.sequences} 组无前置限制的操作脚本出现差异。按首次偏离帧统计，${Object.entries(frames.firstFields).sort((a, b) => b[1] - a[1]).map(([k, n]) => k + ' ' + n).join('，') || '无差异'}。同帧可含多项，忽略单纯计时变化`],
    ['位置扫描', `${sweep.scenes} 个场景，${sweep.points} 个位置，${sweep.images} 对截图，${sweep.inclusiveIssues} / ${sweep.comparableOwners} 个控件有差异信号（含菜单）`],
    ['位置扫描整窗像素', `${rgbFrames} / ${sweep.images} 帧有差异，全部帧共 ${rgbRate}% 像素不同。1280×800 原始 RGB，保留字形抗锯齿、光标和前置偏离的画面`],
    ['位置扫描的限制', `${sweep.blocked} 个候选元素未找到可命中位置。${drift.length ? '以下场景初始状态不同，后续交互标记为不可比。' + drift.join('、') : '全部场景均进入预定视图，后续单次操作仍需分别校验前置状态'}`],
    ['鼠标动作', `停留 ${sweep.actions.dwell} 次，边界 ${sweep.actions.edge} 次，子区域 ${sweep.actions.child} 次，右击 ${sweep.actions.context} 次，按下 ${sweep.actions.press} 次，释放 ${sweep.actions.release} 次，拖动 ${sweep.actions.drag} 次`],
    ['菜单逐项检查', inventory.scenes.filter(s => s.menuTraversal).map(s => s.scene + ' 一级 ' + s.menuTraversal.roots + ' 项、子项 ' + s.menuTraversal.nested + ' 项').join('，') + '。分区采样 ' + sweep.actions.menuHit + ' 次，键盘操作 ' + sweep.actions.menuKey + ' 次。父项失配时保留子项画面并单列不可比'],
    ...inventory.scenes.filter(s => s.menuTraversal?.nested).map(({scene, menuTraversal: m}) => [
      '子菜单同名行复核 ' + scene, '中心高亮相同 ' + m.centers + ' / ' + m.nested + ' 行，按实测行位置复核 ' + m.projected + ' 次，其中高亮或层级不同 ' + m.changed + ' 次。无法复核的行 ' + (m.unavailable.join('、') || '无')]),
    ...inventory.scenes.filter(s => s.listCoverage).map(({scene, listCoverage: l, listEdges}) => [
      '长列表 ' + scene, '可见文件累计 ' + l.visited.join(' / ') + ' 个（VS Code / RSCode），' + l.ticks + ' 次滚轮，' + l.comparable + ' 次可比，其中 ' + l.different + ' 次位移差大于 1px，分区停留 ' + l.dwell + ' 次。另有 ' + listEdges + ' 帧仅裁剪上沿多计一行']),
    ['独立按下前截图', `${inventory.scenes.reduce((n,s)=>n+(s.pairedPresses || 0),0)} 次按下有独立的按下前截图，${sweep.actions.cancel} 次拖出取消，${sweep.actions.dismiss} 次取消录制。按动作记录，前置状态不同的后续信号不判差异`],
    ['输入与控件', `实际输入 ${sweep.actions.typed} 次，${sweep.byIssue.controls.events} 次出现新的状态、结果数或选区差异。未观测的字段单列，未计入差异。${sweep.unobserved.join('、') || '全部可观测'}`],
    ['底部面板和状态栏', `有差异的事件按字段统计。同一事件可能涉及多个字段。终端会话数 ${sweep.byIssue.terminalsCount.events}，分屏数 ${sweep.byIssue.panes.events}，活动终端 ${sweep.byIssue.terminalSelection.events}，问题视图 ${sweep.byIssue.problemTable.events}，输出滚动锁 ${sweep.byIssue.outputLocked.events}，调试查找 ${sweep.byIssue.consoleFind.events}，状态栏选项 ${sweep.byIssue.pickerRows.events}，面板标签右键菜单目标 ${sweep.byIssue.tabContext.events}`],
    ['同一控件的响应分区', `${sweep.byIssue.region.owners} 个控件分区响应不同，${sweep.byIssue.menu.owners} 个控件右击无画面变化`],
    ['交互差异涉及的控件', `菜单命令待核查 ${sweep.byIssue.commands.owners}，指针形态不同 ${sweep.byIssue.pointer.owners}，缺少提示 ${sweep.byIssue.tip.owners}，多出提示 ${sweep.byIssue.extraTip.owners}，子菜单展开不同 ${sweep.byIssue.submenu.owners}`],
    ['状态切换', `${sweep.stateComparable} / ${sweep.stateSteps} 步可比较，${sweep.stateDifferences} 步结果不同`],
    ['圆角', `${33 - corners} / 33 达到原始阈值`],
    ['原生辅助功能', ax?.status || '此任务未在授权桌面运行'],
    ['原生新建窗口', ax?.vs.windows && ax.rs.windows ?
      '⌘⇧N 后 VS Code ' + ax.vs.windows.join(' → ') + '，RSCode ' + ax.rs.windows.join(' → ') : '未测量'],
    ['原生菜单', registry.ax.unavailable || `双端 AX 逐项相同 ${registry.ax.same}，差异 ${registry.ax.different}，缺少 ${registry.ax.missing}，多出 ${registry.ax.extra}`],
    ['命令注册', `${registry.commands.registered} 个 VS Code ID，${registry.commands.rscode} 个 RSCode ID，交集 ${registry.commands.shared} 个。包括内部与扩展命令`],
    ['本地化', `${registry.nls.exact} 条完全一致，${registry.nls.mnemonicOnly} 条仅助记键不同，${registry.nls.different} 条文案不同，${registry.nls.missing} 条缺键`],
    ['进程资源管理器', processMenu ? '存在 Help 菜单入口，次窗口未检验' : 'Help 菜单缺少 Open Process Explorer，无法打开进程树'],
    ['行为断言', `${seen.length - known - unexpected} 个测试通过，${known} 个已知失败探针，${unexpected} 个新失败`],
    ['声明筛查', `2,737 项中 ${ui} 项 UI、${mixed} 项混合，只验其中的可观察行为。另有 ${internal} 项内部测试、${excluded} 项明确排除`],
    ['UI 与交互断言', `${ui + mixed} 项中 ${direct} 个直接对应，${partial} 个部分对应，${probe} 个含差异探针，${unmapped} 个未迁移（${gaps} 个已说明具体缺口，${unmapped - gaps} 个仍待逐项核对）`],
    ['静态引用', `${functions} 个函数逐个扫描。命令共同注册 ${common} / ${commands}，设置已接线并测试 ${wired} / ${settings}。均不计入行为断言`],
  ];
  const lines = [
    '## VS Code 1.151.1 与 RSCode 验证分层结果',
    '',
    '上游版本为 ' + revision + '。各层统计单位不同，不能相加。连续操作中的首次偏离会影响后续命中。',
    '',
    '| 验证项 | 结果 |',
    '| --- | --- |',
    ...rows.map(([name, text]) => '| ' + name + ' | ' + text + ' |'),
    '',
    '### 控件实际采样范围',
    '',
    '按场景和控件去重，只计 VS Code 控件矩形内可比较的命中。多点要求同类指针或停留提示至少有两个不同落点。四项齐全指同一实例有多点、按下、释放和右击记录。它衡量采样范围，不代表动作已通过。边界外的点仍保留在全量记录。',
    '',
    '| 区域 | 控件 | 多点 | 按下 | 释放 | 右击 | 四项齐全 | 内部右击无变化 |',
    '| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |',
    ...sampling.map((row) => '| ' + row.join(' | ') + ' |'),
    '',
    '### 分区像素定位',
    '',
    '取 VS Code 实测矩形，按物理像素面积加权。菜单和提示优先计数。汇总不含有前置限制的帧，交互帧只单列可测区域。所有像素和坐标见 [分区查看](regions.html)。',
    '',
    '| 来源 | 区域 | 帧数 | 差异率 | 非抗锯齿差异 | 抗锯齿差异 |',
    '| --- | --- | ---: | ---: | ---: | ---: |',
    ...areaRows.map((row) => '| ' + row.join(' | ') + ' |'),
    '',
    '### 悬停与右键的主题差异',
    '',
    '| 主题 | 配对帧 | 除计时外有差异 | 移出后提示可见性不同 | 菜单焦点不同 | 非抗锯齿变化像素中位数 |',
    '| --- | ---: | ---: | ---: | ---: | ---: |',
    ...probeBreakdown(refCases).map((row) => '| ' + row.join(' | ') + ' |'),
    '',
    '计时以 25 ms 为间隔采样。离开目标后等待 100 ms 取第一帧，再等待 200 ms 取第二帧。表内各差异列可能重叠。',
    '',
    '### 滚动响应与位移',
    '',
    'RSCode release 构建，1440 × 900，每项 600 帧。滚动每帧输入 30 px，中位数、P95 和 P99 均需低于 8 ms。耗时包含本项目的 CPU 绘制，受本机负载影响。设置页按可见标题估算首行索引，SCM 和问题面板按实际行位置换算距离。',
    '',
    '| 场景 | 位移或历史 | 中位数 ms | P95 ms | P99 ms | 最慢 ms | 判定 |',
    '| --- | --- | ---: | ---: | ---: | ---: | --- |',
    ...frameTimeRows(behavior.runs.rokartur_frame_time).map((row) => '| ' + row.join(' | ') + ' |'),
    '',
    '逐帧证据见 `runs/index.html`，四主题悬停和右键见 `reference/index.html`，调试目标复测见 `debug-hits/index.html`，控件及边界见 `interaction/index.html`，上游逐项映射和缺口见 `coverage.tsv`，失败详情见 `differences.md`。',
    '',
  ];
  assert.deepEqual(Object.keys(behavior.cases).sort(), Object.keys(inputs.cases).sort());
  const ledger = ['上游声明\t行号\t类型\t筛查结果\t界面断言或原因\t移植范围\t本地测试及结果\t未注册的命令引用\t未接线或未测试的设置引用\t断言范围与缺口'];
  const failures = new Map();
  for (const [id, c] of Object.entries(behavior.cases)) {
    const { commands, settings } = ['ui','mixed'].includes(c.kind) ? inputs.cases[id] : {commands:{},settings:{}};
    const tests = c.evidence.map((t) => {
      const run = behavior.runs[t.target];
      const fresh = Object.hasOwn(run.unexpected || {}, t.filter);
      const code = fresh ? '新失败 ' + t.target + '::' + t.filter : run.known[t.filter];
      if (code) {
        const panic = fresh ? run.unexpected[t.filter] : behavior.expected_differences[t.test].panic;
        if (!failures.has(code)) {
          failures.set(code, [
            '### ' + code + ' · ' + t.test, '',
            t.location + ' · [运行记录](' + run.log + ')', '',
            '    ' + panic, '', '    ' + reproduce(run, t.filter), '',
          ]);
        }
        const file = id.split('::')[0];
        const upstream = 'https://github.com/rokartur/rscode/blob/' + revision + '/' + behavior.tree + file + '#L' + c.line;
        failures.get(code).push('- [' + id + '](' + upstream + ') ' + t.note);
      }
      return t.target + '::' + t.filter + ' ' + (code || 'ok') + ' (' + t.scope + ')';
    });
    ledger.push([id, c.line, c.attribute, c.kind, c.review, c.scope, tests.join(', '),
      Object.keys(commands).filter((key) => !commands[key]).join(', '),
      Object.keys(settings).filter((key) => settings[key] !== 'WiredAndTested').join(', '),
      [c.excluded, c.gap, ...c.evidence.map((e) => e.note)].filter(Boolean).join(' | ')].join('\t'));
  }
  assert.equal(ledger.length, 2738);
  assert.equal(failures.size, known + unexpected);
  writeFileSync(path.join(root, 'index.html'), coveragePage(behavior, frames, reference, sweep, reproduce));
  writeFileSync(path.join(root, 'coverage.tsv'), ledger.join('\n') + '\n');
  writeFileSync(path.join(root, 'differences.md'), [
    '# 本次复现的行为差异', '', '新失败会阻断回归检查。已有编号对应本次实际失败的本地测试。下方列出复现命令、上游原文和适配范围。一个测试可能关联多个上游声明。上游预期可能与当前 VS Code 不同，定性时应交叉检查实时操作记录。', '',
    ...[...failures.keys()].sort().map((key) => failures.get(key).join('\n') + '\n'),
  ].join('\n'));
  writeFileSync(path.join(root, 'verification.md'), lines.join('\n'));
  console.log(lines.join('\n'));
  const incomplete = debug.errors || debug.measured !== 15 || debug.requirements || debug.unavailable ||
    suiteErrors || frames.errors || reference.errors || frames.dom !== 169 ||
    frames.measured !== 755 || reference.measured !== 608 || reference.requirements || reference.unavailable;
  if (
    incomplete || unexpected ||
    (process.argv.includes('--strict') &&
      (!processMenu || reference.pixelDifferences || reference.stateDifferences || reference.preconditions ||
        debug.pixelDifferences || debug.stateDifferences || debug.preconditions ||
        frames.pixelDifferences ||
        frames.stateDifferences ||
        frames.blocked ||
        frames.unavailable ||
        frames.requirements ||
        frames.preconditions ||
        sweep.unobserved.length ||
        sweep.inclusiveIssues ||
        sweep.stateDifferences ||
        inventory.scenes.some(({menuTraversal:m, listCoverage:l}) =>
          (m && (m.changed || m.centers !== m.nested)) ||
          (l && (l.visited[0] !== l.visited[1] || l.comparable !== l.ticks))) ||
        drift.length ||
        sweep.stateSteps !== sweep.stateComparable ||
        corners ||
        !ax?.passed ||
        known ||
        probe ||
        partial ||
        unmapped ||
        Object.values(registry).some(
          (r) => r.unavailable || r.different || r.missing || r.extra || r.unverified,
        ) ||
        !registry.commands.stable ||
        registry.commands.shared !== registry.commands.registered ||
        registry.commands.shared !== registry.commands.rscode))
  )
    process.exitCode = 1;
  if (!process.env.PAIR_OUT && !process.env.SWEEP_OUT)
    execFileSync('python3', ['-B', 'scripts/rokartur/cleanup.py', ...(incomplete ? [] : ['--report'])],
      { cwd: REPO_ROOT, stdio: 'inherit' });
}
