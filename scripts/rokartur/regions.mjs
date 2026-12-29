// Partition each existing 2× diff by measured reference boxes. Never infer a part from the default layout.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { REPO_ROOT } from '../ref-dump/common.mjs';

const folder = join(REPO_ROOT, 'target/rokartur');
const load = (...parts) => JSON.parse(readFileSync(join(folder, ...parts), 'utf8'));
export const names = {
  titlebar:'标题栏', activitybar:'活动栏', sidebar:'主侧栏', auxiliarybar:'辅助侧栏', statusbar:'状态栏',
  overlay:'弹层', editor:'编辑区', tabs:'编辑器标签栏', breadcrumbs:'面包屑', panel:'底部面板', panelTabs:'面板标签和工具栏',
  find:'查找框', quick:'快速输入', hover:'悬停框', menu:'菜单', target:'指针目标', other:'其余画面',
};

export function partition(nodes, state, target) {
  const labels = ['other'], boxes = [];
  function add(label, rect) {
    if (!rect) return;
    assert.equal(rect.length, 4);
    assert(rect.every(Number.isFinite) && rect[2] >= 0 && rect[3] >= 0);
    if (!rect[2] || !rect[3]) return;
    if (!labels.includes(label)) labels.push(label);
    boxes.push([labels.indexOf(label), rect]);
  }
  const overlays = [];
  if (nodes) {
    let part;
    for (const n of nodes) {
      const has = (key) => n.cls.split(' ').includes(key);
      if (has('part')) {
        part = ['titlebar','activitybar','sidebar','auxiliarybar','statusbar','editor','panel'].find(has);
        if (part) add(part, n.box);
      } else if (has('monaco-breadcrumbs')) add('breadcrumbs', n.box);
      else if (has('title') && has('tabs')) add('tabs', n.box);
      else if (has('composite') && has('title') && part === 'panel') add('panelTabs', n.box);
      else if (has('quick-input-widget')) overlays.push(['quick', n.box]);
      else if (has('find-widget') && has('visible')) overlays.push(['find', n.box]);
    }
    assert(labels.includes('editor') && labels.includes('statusbar'), 'missing reference parts');
    for (const args of overlays) add(...args);
  } else {
    add('panel', state.panel);
    add('target', target || state.owner?.box);
  }
  add('hover', state.hover?.box);
  for (const m of state.menuDetails) add('menu', m.menu.box);
  return {labels, boxes};
}

export function measure() {
  const frames = [], requests = [];
  for (const source of ['runs','reference']) {
    const {summary, results} = load(source,'report.json');
    assert.equal(summary.scale,2);
    const start = frames.length;
    for (const c of results) {
      if (!c.shots.some((s) => s.fields)) continue;
      const path = source + '/' + c.id;
      const {events} = load(path,'baseline.json');
      const nodes = c.id.startsWith('pixel/') ? load(path,'dom.json').nodes : null;
      const targets = new Map(events.filter((e) => e.targetBox).map((e) => [e.targetName,e.targetBox]));
      for (const s of c.shots) {
        if (!s.fields) continue;
        const {state} = events.find((e) => e.seq === s.seq);
        const target = source === 'reference' ? targets.get(s.name.slice(0,s.name.lastIndexOf('-'))) : null;
        const {labels, boxes} = partition(nodes, state, target);
        requests.push(JSON.stringify({path:join(folder,path,'diff-' + s.seq + '.png'), regions:labels.length,
          boxes, different:s.different, aa:s.antiAliased}));
        frames.push({path, seq:s.seq, name:s.name, labels,
          type:nodes ? 'static' : source === 'reference' ? 'probe' : 'actions',
          limited:Boolean(c.requirements.length || s.preconditions.length),
          first:!!s.firstChange, fields:Object.keys(s.fields), different:s.different, aa:s.antiAliased});
      }
    }
    assert.equal(frames.length - start,summary.measured);
  }
  const data = execFileSync('cargo',['run','--locked','-q','--release','-p','rscode-workbench','--example','rokartur_regions'],
    {cwd:REPO_ROOT,encoding:'utf8',input:requests.join('\n')+'\n',maxBuffer:16e6}).trim().split('\n');
  assert.equal(data.length,frames.length);
  return frames.map(({labels,...frame},i) => {
    const counts = JSON.parse(data[i]);
    assert.equal(counts.length,labels.length);
    return {...frame, areas:Object.fromEntries(labels.map((k,j)=>[k,counts[j]]).filter(([,v])=>v[0]))};
  });
}

if (import.meta.main) {
  const frames = measure();
  writeFileSync(join(folder,'regions.json'),JSON.stringify(frames)+'\n');
  console.log(frames.length, 'full-frame pixel partitions verified');
}

export function verifyAreas(frames, sources) {
  const expected = new Map();
  for (const [source, cases] of Object.entries(sources)) {
    for (const c of cases) for (const s of c.shots) if (s.fields) {
      const key = source + '/' + c.id + '#' + s.seq;
      assert(!expected.has(key), key);
      expected.set(key, s);
    }
  }
  for (const f of frames) {
    const key = f.path + '#' + f.seq, shot = expected.get(key);
    assert(shot, 'unknown or repeated frame ' + key);
    expected.delete(key);
    const sums = [0,0,0];
    for (const [part, values] of Object.entries(f.areas)) {
      assert(Object.hasOwn(names, part) && values.length === 6 && values.every((v) => Number.isSafeInteger(v) && v >= 0));
      const [size,changed,aa,x,y,peak] = values;
      assert(changed+aa <= size && x < 1024 && y < 768 && peak <= Math.min(4096,changed), key);
      for (let i=0;i<3;i++) sums[i]+=values[i];
    }
    assert.deepEqual(sums,[shot.total,shot.different,shot.antiAliased],key);
  }
  assert.equal(expected.size,0,'unpartitioned frames');
}

export function areaSummary(frames) {
  const rows = [];
  for (const [group,type] of [['静态','static'],['脚本','actions'],['四主题','probe']]) {
    const groupFrames = frames.filter((f)=>f.type===type && !f.limited);
    for (const [id,label] of Object.entries(names)) {
      const hits = groupFrames.filter((f)=>f.areas[id]);
      if (!hits.length || id==='other') continue;
      const sum = (i)=>hits.reduce((n,f)=>n+f.areas[id][i],0);
      rows.push([group, label, hits.length, (100*sum(1)/sum(0)).toFixed(2)+'%', sum(1), sum(2)]);
    }
  }
  return rows;
}
