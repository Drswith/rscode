import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { relativeMenus } from './menu-relative.mjs';
import { fixture } from './capture.mjs';
import { environment } from '../rokartur/fixture.mjs';

export async function replay(out, names, jobs = 1) {
  const cargo = [
    'build',
    '--locked',
    '-p',
    'rscode-workbench',
    '--example',
    'interaction_replay',
    '--message-format=json-render-diagnostics',
  ];
  const messages = execFileSync('cargo', cargo, { encoding: 'utf8', maxBuffer: 12 * 1024 * 1024 })
    .trim()
    .split('\n');
  const executable = messages
    .map((line) => JSON.parse(line))
    .find((m) => m.executable && m.target.name === 'interaction_replay')?.executable;
  if (!executable) throw new Error('No replay executable');
  const queue = [...names];
  async function worker() {
    while (queue.length) {
      const scene = queue.shift();
      const dir = path.join(out, scene);
      const plan = JSON.parse(fs.readFileSync(path.join(dir, 'baseline.json')));
      if (plan.error) {
        process.exitCode = 1;
        continue;
      }
      const root = fs.mkdtempSync(path.join(os.tmpdir(), 'rscode-cpui-'));
      try {
        fixture(root, plan.config.delay, plan.config.theme, scene);
        fs.rmSync(path.join(dir, 'replay.json'), { force: true });
        const run = folder => promisify(execFile)(executable, [root, folder], {
          cwd: root,
          timeout: 240000,
          env: environment(root),
        });
        fs.rmSync(path.join(dir, 'relative.json'), { force: true });
        await run(dir);
        await relativeMenus(plan, dir, path.join(root,'relative'), run);
        console.log('replayed', scene);
      } catch (e) {
        console.error(scene, e.message);
        process.exitCode = 1;
      } finally {
        fs.rmSync(root, { force: true, recursive: true, maxRetries: 3 });
      }
    }
  }
  await Promise.all(Array.from({ length: jobs }, worker));
}
