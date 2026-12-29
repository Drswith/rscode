// Keep the strict upstream result in summary.json. CI also distinguishes a new
// failing case from each open CPU rendering issue. No RSCode screenshot baseline.
import { readFileSync, rmSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import assert from 'node:assert/strict';

const known = new Set([
  'input r4 b1 focus',
  'r8 b2',
  'pill h16',
  'translucent border',
  'translucent both',
  'tab top-left only border',
  'top border only r7',
  'left border only r7',
  'uneven border t2 l1',
  'half pt offset',
  'quarter pt offset',
  'probe fill r8',
  'probe fill r4',
  'probe fill r16',
  'probe border r8',
  'probe translucent border r8',
  'backdrop blur',
]);
export function verify({ pinnedLive, liveCpu, pinnedCpu, thresholds }) {
  assert.deepEqual(thresholds, { max: 4, backdrop: 9, backdropInside: 1 });
  assert.equal(pinnedLive.passed, 33, 'Chromium reference differs from upstream');
  for (const group of [pinnedLive, liveCpu, pinnedCpu]) {
    assert.equal(group.total, 33);
    assert.equal(new Set(group.cases.map((c) => c.name)).size, 33);
    assert.equal(group.cases.filter((c) => c.passed).length, group.passed);
    for (const c of group.cases) {
      if (!c.passed) assert(known.has(c.name), 'new corner difference: ' + c.name);
    }
  }
  const failing = liveCpu.cases.filter((c) => !c.passed).map((c) => c.name);
  assert.deepEqual(
    failing,
    pinnedCpu.cases.filter((c) => !c.passed).map((c) => c.name),
  );
  return failing;
}

if (import.meta.main) {
  const file = 'target/rokartur/corners/summary.json';
  rmSync(file, { force: true });
  const child = spawnSync(process.execPath, ['scripts/rokartur/corners.mjs'], { stdio: 'inherit' });
  if (child.error) throw child.error;
  const failing = verify(JSON.parse(readFileSync(file)));
  assert.equal(child.status, failing.length ? 1 : 0);
  if (failing.length) console.warn('::warning::Open CPU corner differences: ' + failing.join(', '));
}
