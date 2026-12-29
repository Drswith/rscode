import test from 'node:test';
import assert from 'node:assert/strict';
import { checkAX, verdict, workbenchWindows } from './a11y.mjs';
import { samples } from './cases.mjs';

test('AX checks require explorer roles, the actual third line and help content', () => {
  const tree = 'AXOutline "Files Explorer"\n AXRow "notes.txt"\n AXTextArea "Editor content"';
  const editor = {line: 2, value: samples['workspace/notes.txt']};
  const help = {value: 'You are in a code editor.'};
  assert.ok(Object.values(checkAX(tree, editor, help)).every(Boolean));
  assert.equal(checkAX(tree, {...editor, line: 1}, help).editorLine, false);
  assert.equal(checkAX(tree, {...editor, value: 'line'}, help).editorLine, false);
  assert.deepEqual(checkAX('AXButton "notes.txt"', {}, {}), {
    outline: false, row: false, textArea: false, editorLine: false, help: false,
  });
});

test('a missing reference cannot classify an RSCode difference', () => {
  const vs = {checks: checkAX('AXOutline (Files Explorer) AXRow (notes.txt) AXTextArea (notes.txt)',
    {line: 2, value: samples['workspace/notes.txt']}, {value: 'You are in a code editor.'}, true)};
  const rs = {checks: checkAX('', {}, {})};
  assert.equal(verdict({vs, rs}), 'different');
  vs.checks.row = false;
  assert.equal(verdict({vs, rs}), 'reference-incomplete');
  assert.equal(verdict({vs: {error: 'timeout'}, rs}), 'reference-incomplete');
});

test('native window count excludes other processes, small panels and overlays', () => {
  const main = { pid: 12, layer: 0, bounds: { width: 1024 }, window_id: 7 };
  const windows = [main, {...main, window_id: 3}, {...main, layer: 2}, {...main, pid: 99},
    {...main, bounds: {width: 120}}];
  assert.deepEqual(workbenchWindows(windows, 12), [3, 7]);
});
