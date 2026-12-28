import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { capture } from './capture.mjs';
import { scenes } from './scenes.mjs';
import { REPO_ROOT } from '../ref-dump/common.mjs';

const { values: opts, positionals: names } = parseArgs({
  allowPositionals: true,
  options: {
    out: { type: 'string', default: 'target/interaction-audit/latest' },
    suite: { type: 'string', default: 'all' },
    stage: { type: 'string', default: 'all' },
    delay: { type: 'string', default: '150' },
    limit: { type: 'string', default: '0' },
    jobs: { type: 'string', default: '1' },
    theme: { type: 'string', default: 'Dark 2026' },
    dense: { type: 'boolean' },
  },
});
const out = path.resolve(opts.out);
const namesToRun = (names.length ? [...new Set(names)] : Object.keys(scenes)).filter(
  (s) => opts.suite === 'all' || (opts.suite === 'state') === s.startsWith('state'),
);
const jobs = Number(opts.jobs),
  config = { theme: opts.theme, delay: Number(opts.delay), limit: Number(opts.limit), dense: !!opts.dense };
if (
  !['all', 'reference', 'replay', 'report'].includes(opts.stage) ||
  !['all', 'original', 'state'].includes(opts.suite) ||
  !namesToRun.length ||
  names.some((s) => !Object.hasOwn(scenes, s) || !namesToRun.includes(s)) ||
  !Number.isInteger(jobs) ||
  jobs < 1 ||
  jobs > 3 ||
  !Number.isInteger(config.delay) ||
  config.delay < 0 ||
  !Number.isInteger(config.limit) ||
  config.limit < 0
)
  throw new Error('Invalid options. See ' + path.dirname(fileURLToPath(import.meta.url)) + '/README.md');
process.chdir(REPO_ROOT);
fs.mkdirSync(out, { recursive: true });
if (['all', 'reference'].includes(opts.stage)) {
  // OS window focus is global, so blur transitions must run in isolation.
  const queue = namesToRun.filter((s) => !s.startsWith('stateBlur'));
  async function worker() {
    while (queue.length) {
      const scene = queue.shift();
      fs.rmSync(path.join(out, scene, 'replay.json'), { force: true });
      const detailed = ['graphActions', 'terminalToolbar', 'statusWithPanel'].includes(scene);
      const plan = await capture(scene, out, { ...config, dense: detailed || config.dense });
      if (plan.error) process.exitCode = 1;
    }
  }
  await Promise.all(Array.from({ length: jobs }, worker));
  queue.push(...namesToRun.filter((s) => s.startsWith('stateBlur')));
  await worker();
}
if (['all', 'replay'].includes(opts.stage)) {
  const { replay } = await import('./replay.mjs');
  await replay(out, namesToRun, jobs);
}
if (opts.stage !== 'reference') {
  const { report } = await import('./report.mjs');
  report(out, namesToRun);
}
