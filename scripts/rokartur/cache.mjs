// Adapted from port/tools/ui/ui-pair-ref-cache.ts at edb1012d.
// Cache only the VS Code side. The CPU build and its results are never reused.
import fs from 'node:fs';
import path from 'node:path';
import { DEFAULT_VSCODE_BIN, VSCODE_APP_RESOURCES } from '../ref-dump/common.mjs';
import { digest } from './cases.mjs';

const readHash = (p) => digest(fs.readFileSync(p));
const artifact = /^(baseline\.json|dom\.json|vs-\d+\.png)$/;
let build;
export function referenceKey(c, input, fingerprint) {
  if (c.steps.some((s) => s.refCache === false)) return null;
  if (!fingerprint) build ??= [
    fs.statSync(DEFAULT_VSCODE_BIN).size,
    ...['package.json', 'product.json'].map((f) => readHash(path.join(VSCODE_APP_RESOURCES, f))),
    ...['publisher.mjs', 'catalog.mjs', 'reference.mjs', 'probes.mjs', 'steps.mjs', 'protocol.mjs',
      '../interaction-audit/dom.mjs', '../ref-dump/common.mjs'].map((f) => readHash(new URL(f, import.meta.url))),
  ];
  return digest(JSON.stringify([input, fingerprint || build]));
}

export function restore(entry, out) {
  if (!fs.existsSync(entry)) return false;
  const files = JSON.parse(fs.readFileSync(path.join(entry, 'hashes.json')));
  const names = Object.keys(files);
  if (!names.includes('baseline.json') || !names.some((f) => f.endsWith('.png'))) return false;
  for (const name of names) {
    const file = path.join(entry, name);
    if (!artifact.test(name) || !fs.existsSync(file) || !fs.lstatSync(file).isFile() ||
        readHash(file) !== files[name]) return false;
  }
  for (const name of names) fs.copyFileSync(path.join(entry, name), path.join(out, name));
  return true;
}

export function storeReference(entry, out) {
  fs.mkdirSync(path.dirname(entry), {recursive: true});
  const staging = fs.mkdtempSync(entry + '.tmp-');
  const old = staging + '.old';
  try {
    const hashes = {};
    for (const name of fs.readdirSync(out).filter((f) => artifact.test(f))) {
      fs.copyFileSync(path.join(out, name), path.join(staging, name));
      hashes[name] = readHash(path.join(staging, name));
    }
    fs.writeFileSync(path.join(staging, 'hashes.json'), JSON.stringify(hashes));
    if (fs.existsSync(entry)) fs.renameSync(entry, old);
    try {
      fs.renameSync(staging, entry);
    } catch (error) {
      if (!fs.existsSync(entry)) throw error;
    }
  } finally {
    for (const dir of [old, staging]) fs.rmSync(dir, {recursive: true, force: true});
  }
}
