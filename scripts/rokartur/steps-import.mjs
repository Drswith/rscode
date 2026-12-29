// Import the pinned JSON instructions and static assets only. Never load extensions.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';

const pin = 'edb1012db1568dacd019ace713bf8994a307dcd4';
const input = process.argv[2] ?? 'target/rokartur/src';
const git = (...args) => execFileSync('git', ['-C', input, ...args]);
const read = path => git('show', pin + ':port/fixtures/' + path);
const output = new URL('./steps/', import.meta.url);
mkdirSync(new URL('product-icons/', output), { recursive: true });
const rows = git('ls-tree', '--name-only', pin + ':port/fixtures/ui-steps').toString().trim().split('\n');
if (rows.length !== 34) throw Error('Incomplete ui-steps corpus');
const cases = rows.map(file => {
  const original = read('ui-steps/' + file);
  const sha256 = createHash('sha256').update(original).digest('hex');
  return '  ' + JSON.stringify(file) + ':' + JSON.stringify({sha256, steps: JSON.parse(original)});
});
writeFileSync(new URL('ui-steps.json', output), '{\n' + cases.join(',\n') + '\n}\n');
writeFileSync(new URL('preview.json', output), JSON.stringify(read('webviews/preview.md').toString()) + '\n');
writeFileSync(new URL('image.png', output), read('webviews/image.png'));
for (const file of ['codicon.woff2', 'package.json', 'theme.json']) {
  writeFileSync(new URL('product-icons/' + file, output), read('extensions/product-icons/' + file));
}
