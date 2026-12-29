// Adapted from rokartur/rscode edb1012d, port/tools/ui/corner-lab (Apache-2.0).
// Copyright (c) 2026 - present Artur Rok. Changes: isolated VS Code, CDP capture, CPU comparison.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { DEFAULT_VSCODE_BIN, REPO_ROOT, loadPlaywright, sha256File, writeJson } from '../ref-dump/common.mjs';
import { revision } from './cases.mjs';
import { environment } from './fixture.mjs';

const fixtures = path.join(REPO_ROOT, 'scripts/rokartur/corners');
const out = path.join(REPO_ROOT, 'target/rokartur/corners');
const source = path.join(fixtures, 'lab.json');
assert.equal(sha256File(source), 'b88223046ccb5a754245bd3bda6084116836a006d4c8612e4fc5d7528bd10206');
assert.equal(sha256File(path.join(fixtures, 'chromium.png')), 'f7cc68a1e91132679fa2251d4de9d10ea6c3b9b77257598a77e9e4ba2704c411');
const lab = JSON.parse(fs.readFileSync(source, 'utf8'));
const cell = 48, columns = 8, scale = 2;
const width = cell * columns, height = cell * Math.ceil(lab.cases.length / columns);
fs.mkdirSync(out, {recursive: true});

// Isolate each box so a path in a neighboring case cannot change Chromium's tile AA.
function draw({sample: c, x, y, page}) {
  let host = document.getElementById('rscode-corner-lab');
  if (!host) {
    host = document.createElement('div');
    host.id='rscode-corner-lab';
    host.style.cssText='all:initial;display:block;position:fixed;inset:0;overflow:hidden;z-index:2147483647;background:'+page;
    document.body.appendChild(host);
    host.attachShadow({mode:'open'});
  }
  const layer = host.shadowRoot;
  layer.replaceChildren();
  function box(parent, style) {
    const element = document.createElement('div');
    Object.assign(element.style, {position: 'absolute', boxSizing: 'border-box'}, style);
    parent.append(element);
    return element;
  }
  const px = v => v + 'px';
  if (c.under) box(layer, {left:px(x+2), top:px(y+2), background:c.under, width:px(c.underWidth??44), height:'44px'});
  const s = c.shadow;
  const node = box(layer, {
    left:px(x + 8 + (c.dx??0)), top:px(y + 8 + (c.dy??0)), width:px(c.w??32), height:px(c.h??32),
    background:c.backdrop ? 'transparent' : c.bg, borderStyle:'solid', borderWidth:c.b.map(px).join(' '),
    borderColor:c.bc??'transparent', borderRadius:c.r.map(px).join(' '),
    boxShadow:s ? ['0',px(s.y),px(s.blur),px(s.spread),s.color].join(' ') : 'none',
    overflow:c.child?'hidden':'visible', isolation:c.backdrop?'isolate':'auto',
  });
  if (c.child) box(node, {top:0, left:0, right:0, height:px(c.child.h), background:c.child.bg});
  if (c.backdrop) box(node, {inset:0, borderRadius:px(c.r[0]-c.b[0]), background:c.bg, backdropFilter:'blur('+px(c.backdrop)+')'});
  return [innerWidth, innerHeight, devicePixelRatio];
}

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'rscode-corners-'));
let app;
try {
  const profile = path.join(root, 'profile');
  writeJson(path.join(profile, 'User/settings.json'), {'update.mode':'none', 'telemetry.telemetryLevel':'off', 'workbench.startupEditor':'none'});
  app = await loadPlaywright()._electron.launch({
    executablePath: DEFAULT_VSCODE_BIN, cwd: root, env: environment(root), timeout: 60000,
    args: ['--new-window','--user-data-dir='+profile, '--extensions-dir='+path.join(root,'extensions'), '--disable-extensions',
      '--use-mock-keychain', '--disable-workspace-trust', '--locale=en-US',
      '--skip-welcome', '--skip-release-notes', '--disable-updates', '--force-color-profile=srgb',
      '--force-device-scale-factor=2', '--disable-background-networking', '--proxy-server=127.0.0.1:1',
      '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding', '--disable-background-timer-throttling'],
  });
  const win = await app.firstWindow({timeout:45000});
  await win.waitForSelector('.part.titlebar', {timeout:45000});
  const version = await app.evaluate(({app}) => app.getVersion());
  assert.equal(version, '1.151.1');
  const cdp = await app.context().newCDPSession(win);
  await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor:scale, mobile:false});
  for (const [i, sample] of lab.cases.entries()) {
    const x = i%columns * cell, y = Math.floor(i/columns)*cell;
    assert.deepEqual(await win.evaluate(draw, {sample,x,y,page:lab.page}), [width, height, scale]);
    await sleep(i===0?1500:300);
    const png = await win.screenshot({scale:'device',timeout:12000});
    assert.deepEqual([png.readUInt32BE(16),png.readUInt32BE(20)], [width*scale,height*scale]);
    fs.writeFileSync(path.join(out,'case-'+i+'.png'), png);
  }
  writeJson(path.join(out,'capture.json'), {version,revision,width,height,scale,count:lab.cases.length});
} finally {
  if (app) {
    const child = app.process();
    const timer = setTimeout(()=>child.kill('SIGKILL'),5000);
    try { await app.close(); } finally { clearTimeout(timer); }
  }
  fs.rmSync(root,{recursive:true,force:true,maxRetries:5});
}
const result = spawnSync('cargo', ['run','--locked','-p','rscode-workbench','--example','rokartur_corners','--',out],
  {cwd:REPO_ROOT,stdio:'inherit'});
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
