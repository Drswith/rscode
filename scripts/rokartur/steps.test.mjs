import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { digest, revision, isolateFixtureGit } from './cases.mjs';
import { setup } from './fixture.mjs';
import { makePlan } from './protocol.mjs';
import { stepCases } from './steps.mjs';

isolateFixtureGit(process.env);

test('all ui-steps traces retain their original order, actions and shot names', () => {
  const cases = stepCases();
  assert.equal(cases.length, 34);
  assert.equal(new Set(cases.map(c => c.id)).size, 34);
  const checkout = new URL('../../target/rokartur/src/.git', import.meta.url);
  const events = cases.flatMap(c => {
    assert.equal(c.source, 'port/fixtures/ui-' + c.id + '.json');
    assert.match(c.sha256, /^[a-f0-9]{64}$/);
    if (existsSync(checkout)) {
      const raw = execFileSync('git', ['show', revision + ':' + c.source], {cwd: new URL('./', checkout)});
      assert.equal(digest(raw), c.sha256);
      assert.deepEqual(JSON.parse(raw), c.steps);
    }
    return makePlan(c).events;
  });
  assert.equal(events.filter(e => e.phase === 'shot').length, 127);
  assert.equal(events.filter(e => e.op === 'restart').length, 5);
  assert.equal(events.filter(e => e.op === 'launch').length, 2);
  assert.equal(events.filter(e => e.op === 'down').length, 17);
});

test('isolated fixtures provide the intended files, scrollbar geometry, SCM badge and theme', t => {
  const root = mkdtempSync(join(tmpdir(), 'rscode-ui-steps-'));
  t.after(() => rmSync(root, {recursive: true, force: true}));
  for (const c of stepCases()) {
    const dir = join(root, c.id);
    const ws = setup(dir, c, 'rs');
    for (const name of [...c.paths, ...c.steps.flatMap(s => s.launch ?? [])]) {
      assert.ok(existsSync(join(ws, name)), c.id + ' missing ' + name);
    }
    if (c.id === 'steps/edge-scrollbar-compact') {
      assert.equal(readFileSync(join(ws, 'long.txt'), 'utf8').split('\n').length, 400);
    }
    if (c.id === 'steps/edge-scrollbar-explorer') assert.equal(readdirSync(ws).length, 200);
    if (c.id === 'steps/activity-badge') {
      const status = execFileSync('git', ['status', '--porcelain'], {cwd: ws, encoding: 'utf8'});
      assert.equal(status, ' M notes.txt\n?? untracked.txt\n');
    }
    if (c.id === 'steps/markdown-preview') {
      assert.match(readFileSync(join(ws, 'preview.md'), 'utf8'), /item 2/);
      assert.equal(digest(readFileSync(join(ws, 'image.png'))), '8e290b37487243b779e12c323c96c71cae6a5389cf630dae0c895a17ced1d76c');
    }
    if (c.id === 'steps/product-icons') {
      const files = join(dir, 'extensions/port.product-icons-0.0.1/extension');
      assert.deepEqual(readdirSync(files).sort(), ['codicon.woff2', 'package.json', 'theme.json']);
      const reference = join(root, 'vs');
      setup(reference, c, 'vs');
      const [theme] = JSON.parse(readFileSync(join(reference, 'extensions/extensions.json')));
      assert.deepEqual(readdirSync(theme.location.path).sort(), ['codicon.woff2', 'package.json', 'theme.json']);
    }
  }
});
