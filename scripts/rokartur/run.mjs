import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFile, execFileSync } from 'node:child_process';
import { promisify } from 'node:util';
import assert from 'node:assert/strict';
import { writeJson } from '../ref-dump/common.mjs';
import { pixelCases, isolateFixtureGit } from './cases.mjs';
import { probeCases } from './probes.mjs';
import { makePlan, verifyPtyPlan, identity as planIdentity } from './protocol.mjs';
import { capture } from './reference.mjs';
import { setup, environment } from './fixture.mjs';
import { referenceKey, restore, storeReference } from './cache.mjs';

isolateFixtureGit(process.env);
const jobs = Number(process.env.PAIR_JOBS || 2);
assert(Number.isInteger(jobs) && jobs > 0 && jobs <= 8);
const mode = process.argv[2] || 'all';
assert(['all', 'reference', 'replay'].includes(mode));
const select = process.argv.slice(3);
const probes = select[0]?.split('/')[0] === 'probe';
const debug = select[0]?.split('/')[0] === 'debug-hit';
const out = path.resolve(process.env.PAIR_OUT || 'target/rokartur/' + (debug ? 'debug-hits' : probes ? 'reference' : 'runs'));
const corpus = debug ? (await import('./catalog.mjs')).debugHits() : probes ? probeCases() :
  select.length === 1 && select[0] === 'pixel' ? pixelCases() : (await import('./catalog.mjs')).cases();
const queue = corpus.filter(
  (c) => !select.length || select.some((s) => c.id === s || c.id.startsWith(s + '/')),
);
assert(queue.length, 'empty selection');
assert(new Set(queue.map((c) => c.id)).size === queue.length);
let exe;
if (mode !== 'reference') {
  const lines = execFileSync(
    'cargo',
    [
      'build',
      '--locked',
      '-p',
      'rscode-workbench',
      '--example',
      'interaction_replay',
      '--message-format=json-render-diagnostics',
    ],
    { encoding: 'utf8', maxBuffer: 2e7 },
  );
  exe = lines
    .trim()
    .split('\n')
    .map((s) => JSON.parse(s))
    .find((e) => e.target?.name === 'interaction_replay' && e.executable).executable;
}
async function isolated(job) {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'rscode-pair-'));
  try {
    return await job(tmp);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 5 });
  }
}
const message = (e) => String(e.message).replaceAll(os.homedir(), '<HOME>').slice(0, 700);
async function run(c) {
  assert(/^[a-z0-9_/-]+$/i.test(c.id));
  const dir = path.join(out, c.id),
    file = dir + '/baseline.json';
  let plan = makePlan(c);
  let cached = false;
  fs.mkdirSync(dir, { recursive: true });
  const identity = planIdentity(c, plan);
  if (mode === 'replay') {
    assert(!c.steps.some((step) => step.refCache === false), 'this fixture requires a fresh capture');
    plan = JSON.parse(fs.readFileSync(file));
    assert.equal(plan.identity, identity, 'stale baseline ' + c.id);
  } else {
    plan.identity = identity;
    for (const f of fs.readdirSync(dir))
      if (/^(?:(?:vs|rs|diff)-\d+\.png|(?:result|replay|baseline|unavailable|window-inputs|dom)\.json)$/.test(f))
        fs.unlinkSync(path.join(dir, f));
    if (!plan.excluded) {
      const key = process.env.PAIR_CACHE && referenceKey(c, identity);
      const entry = key && path.resolve(process.env.PAIR_CACHE, key);
      if (entry && !process.env.REF_FRESH && restore(entry, dir)) {
        plan = JSON.parse(fs.readFileSync(file));
        assert.equal(plan.identity, identity, 'wrong cache entry');
        cached = true;
      } else {
        try {
          await isolated((tmp) => capture(c, plan, tmp, dir));
        } catch (err) {
          plan.referenceError = message(err);
        }
        writeJson(file, plan);
        if (entry && !plan.referenceError && !plan.events.some((e) => e.missing))
          storeReference(entry, dir);
      }
    } else writeJson(file, plan);
  }
  const result = {
    id: c.id,
    identity,
    cached,
    excluded: plan.excluded,
    requirements: [...plan.requirements],
    referenceError: plan.referenceError,
  };
  if (mode !== 'reference' && !plan.excluded) {
    for (const name of ['replay', 'unavailable', 'window-inputs']) fs.rmSync(dir + '/' + name + '.json', { force: true });
    try {
      await isolated(async (tmp) => {
        setup(tmp, c, 'rs');
        const env = environment(tmp);
        if (!plan.openPaths.includes('.')) env.SHELL = '/usr/bin/false';
        if (c.pty) {
          verifyPtyPlan(c, plan);
          env.SHELL = '/bin/zsh';
          env.PATH = '/usr/bin:/bin:/usr/sbin:/sbin';
          env.RSCODE_AUDIT_PTY = '1';
        }
        await promisify(execFile)(exe, [tmp, dir], { cwd: tmp, timeout: c.targets ? 480000 : 220000, env });
      });
    } catch (err) {
      result.replayError = message(err);
    }
  }
  writeJson(dir + '/result.json', result);
  console.log(
    new Date().toISOString(),
    c.id,
    plan.excluded ? 'excluded' : (result.referenceError || result.replayError || mode).slice(0, 150),
  );
  if (result.referenceError || result.replayError) process.exitCode = 1;
}
const worker = async () => {
  while (queue.length) {
    const c = queue.shift();
    try {
      await run(c);
    } catch (e) {
      console.error(c.id, message(e));
      process.exitCode = 1;
    }
  }
};
await Promise.all(Array.from({ length: jobs }, worker));
