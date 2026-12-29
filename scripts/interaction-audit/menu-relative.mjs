// Keep same-coordinate results intact. Independently open each matching RSCode
// flyout, sweep its height and reapply the VS Code probes inside matched rows.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';

const move = (seq, point, wait = 0) => ({
  seq, point, wait, phase: 'relative', op: 'move', key: '', state: {menuPath: []},
});

export function project(point, [x,y,w,h], [left,top,width,height]) {
  const [px,py] = point;
  const dx = Math.round((px-x) * (width-1) / (w-1));
  const dy = py < y ? -1 : py >= y+h ? height : Math.round((py-y)*(height-1)/(h-1));
  return [left+dx, top+dy];
}

export async function relativeMenus(plan, dir, tmp, run) {
  const roots = plan.events.filter(e => e.phase === 'submenuOpen');
  if (!roots.length) return;
  const source = JSON.parse(fs.readFileSync(path.join(dir, 'replay.json')));
  const start = plan.events.slice(0, plan.events.findIndex(e => e.phase === 'base')+1)
    .map(e => ({...e, image:undefined}));
  const output = {};
  fs.mkdirSync(tmp);
  for (const root of roots) {
    const parent = root.state.menuPath[0];
    const children = plan.inventory.targets.filter(t => t.parent === root.owner);
    const targets = new Map(children.map((t,i) => [t.owner, {...t, label:root.state.menus[1].items[i].name}]));
    const shots = plan.events.filter(e => targets.has(e.owner) && ['dwell','menuHit'].includes(e.phase));
    const seen = source.find(r => r.submenuParent === parent && r.menuPath[0] === parent && r.menu &&
      r.point[0] >= r.menu[0] && r.point[0] < r.menu[0]+r.menu[2] &&
      r.point[1] >= r.menu[1] && r.point[1] < r.menu[1]+r.menu[3]);
    const open = seen && move(100000,seen.point,550);
    async function replay(moves) {
      fs.writeFileSync(path.join(tmp,'baseline.json'), JSON.stringify({initialSize:plan.initialSize, events:[...start,open,...moves]}));
      await run(tmp);
      const result = JSON.parse(fs.readFileSync(path.join(tmp,'replay.json'))).filter(r => r.seq >= open.seq);
      assert.equal(result.length, moves.length+1);
      assert.equal(result.shift().submenuParent, parent, 'could not reopen ' + parent);
      return result;
    }
    const boxes = new Map();
    if (seen) {
      const [x,y,w,h] = seen.submenu;
      const sweep = Array.from({length: Math.ceil(h)}, (_,i) =>
        move(100001+i, [Math.floor(x+w/2), Math.ceil(y)+i]));
      const measured = await replay(sweep);
      for (const item of seen.submenuRows) {
        const hit = measured.filter(r => r.submenuParent === parent && r.menuPath[1] === item.name);
        if (!hit.length) continue;
        const first = hit[0].point[1];
        assert.equal(hit.at(-1).point[1] - first + 1, hit.length, 'ambiguous menu row ' + item.name);
        boxes.set(item.name, [Math.round(x)+1,first,Math.round(w)-2,hit.length]);
      }
    }
    const probes = [];
    for (const e of shots) {
      const t = targets.get(e.owner), box = boxes.get(t.label);
      const match = output[e.seq] = {parent,label:t.label,box};
      if (!box) {
        match.reason = !seen ? 'parent' : seen.submenuRows.some(row => row.name === t.label) ? 'noHit' : 'missing';
        continue;
      }
      const event = move(100001+e.seq, project(e.point,t.rect,box),e.wait);
      if (e.image) {
        event.image = 'vs-' + event.seq + '.png';
        fs.copyFileSync(path.join(dir,'vs-' + e.seq + '.png'),path.join(tmp,event.image));
      }
      probes.push(event);
    }
    if (!probes.length) continue;
    for (const r of await replay(probes)) {
      const seq = r.seq-100001, match = output[seq];
      match.point = r.point;
      match.menuPath = r.menuPath;
      match.submenuParent = r.submenuParent;
      if (r.image) {
        match.image = 'relative-' + seq + '.png';
        fs.copyFileSync(path.join(tmp, r.image),path.join(dir,match.image));
      }
    }
  }
  fs.writeFileSync(path.join(dir,'relative.json'),JSON.stringify(output));
}
