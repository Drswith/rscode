import test from 'node:test';
import assert from 'node:assert/strict';
import { firstJson, descriptors } from './registry-capture.mjs';
import {
  menuRows,
  compareMenus,
  readTags,
  auditDescriptors,
  compareCommands,
  shortcut,
  axBinding,
} from './registry.mjs';

test('IPC reader stops before trailing protocol bytes and respects escapes', () => {
  const data = { menus: { File: { items: [{ label: 'a}b"c\\' }] } }, keybindings: {} };
  assert.deepEqual(firstJson(JSON.stringify(data) + '\0ignored{'), data);
  assert.throws(() => firstJson('{"menus":{'));
});

test('AX key codes and editor chords preserve modifiers and chord order', () => {
  assert.equal(axBinding({ AXMenuItemCmdChar: 'P', AXMenuItemCmdModifiers: 1 }), shortcut('Shift+Cmd+P'));
  assert.equal(axBinding({ AXMenuItemCmdChar: '\uf704', AXMenuItemCmdModifiers: 8 }), 'f1');
  assert.equal(
    axBinding({ AXMenuItemCmdChar: '\uf702', AXMenuItemCmdModifiers: 14 }),
    shortcut('Control+Option+Left'),
  );
  assert.equal(axBinding({ AXMenuItemCmdVirtualKey: 126, AXMenuItemCmdModifiers: 0 }), shortcut('Cmd+Up'));
  assert.equal(shortcut('⌘K ⇧⌘S'), shortcut('Cmd+K Shift+Cmd+S'));
  assert.notEqual(shortcut('⌘K ⌘S'), shortcut('⌘S ⌘K'));
});

const save = { id: 'save', label: '&&Save' };
const ipc = {
  menus: { File: { items: [save, { id: 'vscode.menubar.separator' }, save] } },
  keybindings: { save: { label: 'Cmd+S' } },
};
const rsMenus = [
  {
    label: 'File',
    submenu: [
      { label: 'Save', id: 'wrong', shortcut: '⌘S' },
      { label: 'Save', id: 'save', checked: true },
    ],
  },
];

test('duplicate menu labels count separately, retaining separators and field deltas', () => {
  const menus = compareMenus({ menubar: ipc }, { menus: rsMenus, native: { unavailable: 'test' } });
  const { counts, rows } = menus.model;
  assert.equal(counts.reference, 4);
  assert.equal(counts.rscode, 3);
  assert.equal(counts.missing, 1);
  assert.equal(counts.same, 1);
  assert.equal(counts.different, 2);
  assert.deepEqual(rows[1].delta, ['id']);
  assert.deepEqual(rows[3].delta, ['index', 'checked', 'shortcut']);
  assert.equal(menus.native.counts.unavailable, 'test');
  assert.equal(menus.ax.counts.unavailable, 'test');
  assert.equal(menuRows(rsMenus, { model: true }).size, 3);
});

test('application menu keeps the real label while matching submenus on both native sources', () => {
  const app = (label) => [{ label, enabled: true, submenu: [{ label: 'Services', enabled: true }] }];
  const menus = compareMenus(
    { native: app('Code'), ax: { items: app('Code') } },
    { native: { items: app('rscode') } },
  );
  for (const name of ['native', 'ax']) {
    assert.equal(menus[name].counts.same, 1);
    assert.equal(menus[name].counts.fields.label, 1);
  }
  assert.ok(menus.model.counts.unavailable);
});

const table = [
  { nlsKey: 'a::file', message: '&&File' },
  { nlsKey: 'b::save', message: 'Save' },
];
test('NLS lookup uses module and key, preserves mnemonic deltas and fails on unsupported declarations', () => {
  const constants = descriptors('pub const FILE: NlsKey = NlsKey::new("a","file","File");');
  const rs = {
    descriptors: constants,
    commands: [{ id: 'save', titleKey: { module: 'x', key: 'save', text: 'Save' } }],
  };
  const { counts } = auditDescriptors(rs, table);
  assert.equal(counts.mnemonicOnly, 1);
  assert.equal(counts.missing, 1);
  assert.throws(() => descriptors('pub const A: NlsKey = OTHER;'));
});

test('tagged action comparison requires a unique exact ID and label from both reloads', () => {
  const marker0 = '\uE000\uE001\uE001',
    marker1 = '\uE000\uE001\uE002';
  const action = { command: 'save', label: 'File: Save', keybinding: '⌘S' };
  const tagged = { ...action, label: 'File' + marker0 + ': Save' + marker1 };
  const vs = {
    commands: { ids: ['save', '_private'], actions: [action], contextKeys: [] },
    tagged: { length: 2, actions: [tagged] },
  };
  const rs = {
    commands: [
      {
        id: 'save',
        label: action.label,
        keybinding: 'Cmd+S',
        titleKey: { module: 'b', key: 'save' },
        categoryKey: { module: 'a', key: 'file' },
      },
    ],
    shortcutLabels: { save: action.label },
  };
  const result = compareCommands(vs, rs, table);
  assert.equal(result.counts.shared, 1);
  assert.equal(result.palette.counts.same, 1);
  assert.deepEqual(result.missing, ['_private']);
  vs.tagged.actions.push(tagged);
  assert.equal(compareCommands(vs, rs, table).palette.counts.unverified, 1);
  vs.tagged.actions = [{ ...tagged, command: 'saveAs' }];
  assert.equal(compareCommands(vs, rs, table).palette.counts.unverified, 1);
  vs.tagged.actions = [{ ...tagged, label: tagged.label + marker1 }];
  assert.equal(compareCommands(vs, rs, table).palette.counts.unverified, 1);
  assert.throws(() => readTags(marker1, []));
});
