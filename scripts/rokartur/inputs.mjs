// Inventory only. A literal can occur in a negative assertion or in a test fixture.
// Registration is neither necessary nor sufficient to pass a behavioral assertion.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { REPO_ROOT, writeJson } from '../ref-dump/common.mjs';
import { revision, pinned } from './cases.mjs';

const literals = pinned(
  'behavior-inputs',
  '177aa1abacb109544a7fcd8e1e25cdffdb94e3cf809e2003646825009ad5a641',
);
const index = readFileSync(new URL('behavior-index.tsv', import.meta.url), 'utf8')
  .trim()
  .split('\n');
assert.equal(literals.length, index.length);
assert.equal(index.length, 2737);
const json = (file) => JSON.parse(readFileSync(path.join(REPO_ROOT, file)));
const spec = json('specs/vscode-1.151.1-ref/ref-core-settings.json');
assert.equal(spec.vscode_version, '1.151.1');

export function compareInputs(vs, rs) {
  const commands = new Set(vs.commands.ids);
  const local = new Set(rs.commands.map((r) => r.id));
  const settings = new Set(spec.settings.map((s) => s.key));
  const used = new Set(),
    options = new Set();
  const cases = {};
  for (const [i, keys] of literals.entries()) {
    const [file, , , name] = index[i].split('\t');
    const row = { commands: {}, settings: {} };
    for (const key of keys) {
      if (commands.has(key)) {
        row.commands[key] = local.has(key);
        used.add(key);
      }
      if (settings.has(key)) {
        row.settings[key] = rs.settings[key] ?? 'Unlisted';
        options.add(key);
      }
    }
    cases[file + '::' + name] = row;
  }
  const rows = Object.values(cases);
  assert.equal(rows.length, 2737);
  const stats = {
    functions: rows.length,
    withCommand: rows.filter((r) => Object.keys(r.commands).length).length,
    commands: used.size,
    common: [...used].filter((k) => local.has(k)).length,
    withSetting: rows.filter((r) => Object.keys(r.settings).length).length,
    settings: options.size,
    wired: [...options].filter((k) => rs.settings[k] === 'WiredAndTested').length,
  };
  return { revision, stats, cases };
}
if (import.meta.main) {
  const dir = 'target/rokartur/registry/';
  const result = compareInputs(json(dir + 'vs.json'), json(dir + 'rs.json'));
  assert(result.stats.commands > 0 && result.stats.common > 0 && result.stats.wired > 0);
  writeJson(path.join(REPO_ROOT, dir, 'inputs.json'), result);
  console.log('Registry references in test bodies, independent of assertion results', result.stats);
}
