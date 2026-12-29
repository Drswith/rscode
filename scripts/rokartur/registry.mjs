// Run with node scripts/rokartur/registry.mjs [--report] [--strict].
// See registry-capture.mjs for provenance and isolation. Outputs are diagnostics, never product data.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { writeJson } from '../ref-dump/common.mjs';
import { captureRegistry, out } from './registry-capture.mjs';

const symbols = {
  '⌃': 'ctrl+',
  '⇧': 'shift+',
  '⌥': 'alt+',
  '⌘': 'cmd+',
  '←': 'left',
  '↑': 'up',
  '→': 'right',
  '↓': 'down',
  '↩': 'enter',
  '⏎': 'enter',
  '⇥': 'tab',
  '⎋': 'escape',
  '⌫': 'backspace',
  '⌦': 'delete',
};
const aliases = { command: 'cmd', option: 'alt', control: 'ctrl', return: 'enter', esc: 'escape', plus: '+' };

export function shortcut(value) {
  if (!value || value === 'Not set') return '';
  return value
    .toLowerCase()
    .split(/\s+/)
    .map((chord) => {
      const normalized = [...chord].map((c) => symbols[c] ?? c).join('');
      const parts = normalized
        .replace(/\+\+$/, '+plus')
        .split('+')
        .map((k) => aliases[k] ?? k);
      const key = parts.pop();
      return [...parts.sort(), key].join('+');
    })
    .join(' ');
}

export function axBinding(item) {
  const arrows = { 123: 'Left', 124: 'Right', 125: 'Down', 126: 'Up' };
  let c = item.AXMenuItemCmdChar || arrows[item.AXMenuItemCmdVirtualKey];
  if (!c) return '';
  const code = c.charCodeAt(0),
    mods = item.AXMenuItemCmdModifiers ?? 0;
  if (code >= 0xf704 && code <= 0xf726) c = 'F' + (code - 0xf703);
  else
    c =
      {
        0xf700: 'Up',
        0xf701: 'Down',
        0xf702: 'Left',
        0xf703: 'Right',
        13: 'Enter',
        9: 'Tab',
        32: 'Space',
        27: 'Escape',
        8: 'Backspace',
        127: 'Delete',
      }[code] ?? c;
  return shortcut(
    [!(mods & 8) && 'Cmd', mods & 1 && 'Shift', mods & 2 && 'Alt', mods & 4 && 'Ctrl', c]
      .filter(Boolean)
      .join('+'),
  );
}

// Preserve occurrence and ordinal within each branch, including separators and duplicate labels.
export function menuRows(entries, { model = false, bindings = {}, ax = false } = {}) {
  const rows = new Map();
  function walk(nodes, parents) {
    const seen = new Map();
    for (const [index, item] of nodes.entries()) {
      const children = item.submenu?.items ?? item.submenu;
      const type = children
        ? 'submenu'
        : item.type === 'separator' || item.id === 'vscode.menubar.separator'
          ? 'separator'
          : 'normal';
      const label = model ? (item.label ?? '').replaceAll('&&', '') : (item.label ?? '');
      // Match each product's application branch, while retaining the actual label difference.
      const name =
        !model && !parents.length && index === 0
          ? '[application]'
          : type === 'separator'
            ? '[separator]'
            : label.replaceAll('…', '...');
      const occurrence = (seen.get(name) ?? 0) + 1;
      seen.set(name, occurrence);
      const branch = [...parents, [name, occurrence]],
        key = JSON.stringify(branch);
      const row = { path: branch, index, label, type };
      if (type !== 'separator') {
        row.enabled = item.enabled ?? (model ? true : null);
        row.checked = item.checked ?? false;
        row.shortcut = ax
          ? axBinding(item)
          : shortcut(model ? (bindings[item.id]?.label ?? item.shortcut) : item.accelerator);
        if (model && type === 'normal') row.id = item.id ?? null;
        if (model && type === 'submenu' && parents.length) row.submenuId = item.id ?? null;
      }
      rows.set(key, row);
      if (children) walk(children, branch);
    }
  }
  walk(entries, []);
  return rows;
}

function compareMaps(vs, rs, fields) {
  const rows = [],
    counts = { reference: vs.size, rscode: rs.size, same: 0, different: 0, missing: 0, extra: 0, fields: {} };
  for (const key of new Set([...vs.keys(), ...rs.keys()])) {
    const left = vs.get(key),
      right = rs.get(key);
    const delta = left && right ? fields.filter((k) => left[k] !== right[k]) : [];
    const status = !left ? 'extra' : !right ? 'missing' : delta.length ? 'different' : 'same';
    counts[status]++;
    for (const k of delta) counts.fields[k] = (counts.fields[k] ?? 0) + 1;
    rows.push({ key, status, delta, vs: left, rs: right });
  }
  return { counts, rows };
}

export function compareMenus(vs, rs) {
  const fields = ['index', 'label', 'type', 'enabled', 'checked', 'shortcut'];
  const model = vs.menubar?.menus
    ? compareMaps(
        menuRows(
          Object.entries(vs.menubar.menus).map(([label, submenu]) => ({ label, submenu })),
          { model: true, bindings: vs.menubar.keybindings },
        ),
        menuRows(rs.menus, { model: true }),
        [...fields, 'id', 'submenuId'],
      )
    : { counts: { unavailable: 'missing IMenubarData' } };
  const native = rs.native?.items?.length
    ? compareMaps(
        menuRows(vs.native.filter((item) => item.visible !== false)),
        menuRows(rs.native.items, { ax: true }),
        fields,
      )
    : { counts: { unavailable: rs.native?.unavailable ?? 'no AX menu' } };
  const ax =
    vs.ax?.items?.length && rs.native?.items?.length
      ? compareMaps(menuRows(vs.ax.items, { ax: true }), menuRows(rs.native.items, { ax: true }), fields)
      : { counts: { unavailable: vs.ax?.unavailable ?? rs.native?.unavailable ?? 'no AX menu' } };
  return { model, native, ax };
}

const marker = /\uE000([\uE001-\uF000])([\uE001-\uF000])/gu;
const untag = (text) => text?.replaceAll(marker, '');
const nlsId = (d) => (d ? d.module + '::' + d.key : null);
export function readTags(text, table) {
  return [...(text ?? '').matchAll(marker)].map(([raw, a, b], i, matches) => {
    const index = (a.charCodeAt(0) - 0xe001) * 4096 + b.charCodeAt(0) - 0xe001;
    assert(table[index], 'unknown NLS index ' + index);
    const end = matches[i].index + raw.length;
    return { index, key: table[index].nlsKey, end };
  });
}

function readTagsForAction(action, table) {
  const { label, description } = action;
  const tags = readTags(label, table);
  const categoryKey = tags.length && label.slice(tags[0].end).startsWith(': ') ? tags[0].key : null;
  const titleTags = tags.slice(categoryKey ? 1 : 0);
  // A title built from other localized arguments isn't a single NLS message.
  return {
    command: action.command,
    label: untag(label),
    description: untag(description),
    titleKey: titleTags.length === 1 && titleTags[0].end === label.length ? titleTags[0].key : null,
    categoryKey,
    labelKeys: tags.map((t) => t.key),
    descriptionKeys: readTags(description, table).map((t) => t.key),
  };
}

function groupById(items, key) {
  const map = new Map();
  for (const item of items) {
    const id = key(item);
    if (!map.has(id)) map.set(id, []);
    map.get(id).push(item);
  }
  return map;
}

export function auditDescriptors(rs, table) {
  const byKey = groupById(table, (row) => row.nlsKey);
  const descriptors = [...rs.descriptors];
  for (const { id, titleKey, categoryKey } of rs.commands) {
    if (titleKey) descriptors.push({ ...titleKey, name: id + '.title' });
    if (categoryKey) descriptors.push({ ...categoryKey, name: id + '.category' });
  }
  const rows = [],
    counts = {
      messages: table.length,
      constants: rs.descriptors.length,
      bindings: descriptors.length - rs.descriptors.length,
      exact: 0,
      mnemonicOnly: 0,
      different: 0,
      missing: 0,
    };
  for (const d of descriptors) {
    const key = nlsId(d);
    const messages = (byKey.get(key) ?? []).map((x) => x.message);
    const status = !messages.length
      ? 'missing'
      : messages.includes(d.text)
        ? 'exact'
        : messages.some((s) => s.replaceAll('&&', '') === d.text)
          ? 'mnemonicOnly'
          : 'different';
    counts[status]++;
    rows.push({ name: d.name, key, rs: d.text, vs: messages, status });
  }
  return { counts, rows };
}

function menuNls(menus, table) {
  const keys = [];
  function visit(scope, items) {
    for (const item of items) {
      const tags = readTags(item.label, table);
      if (tags.length)
        keys.push({ scope, id: item.id, label: untag(item.label), keys: tags.map((t) => t.key) });
      if (item.submenu) visit(scope + '/' + item.id, item.submenu.items);
    }
  }
  for (const [scope, root] of Object.entries(menus ?? {})) visit(scope, root.items);
  return keys;
}

export function compareCommands(vs, rs, table) {
  const { ids, actions, contextKeys, error } = vs.commands;
  if (error) return { counts: { unavailable: error } };
  const valid = vs.tagged?.length === table.length && vs.tagged.actions?.length;
  const tagged = valid ? vs.tagged.actions.map((a) => readTagsForAction(a, table)) : [];
  const menuKeys = valid ? menuNls(vs.tagged.menubar?.menus, table) : [];
  const mapped = groupById(tagged, (t) => JSON.stringify([t.command, t.label]));
  const reference = new Set(ids),
    rscode = new Set(rs.commands.map((c) => c.id));
  const rows = rs.commands.map((d) => ({ id: d.id, registered: reference.has(d.id) }));
  const counts = {
    registered: reference.size,
    rscode: rscode.size,
    shared: rows.filter((i) => i.registered).length,
    actions: actions.length,
    contextKeys: contextKeys.length,
    stable: vs.commands.stable,
    taggedActions: tagged.filter((t) => t.labelKeys.length).length,
    singleTitleKeys: tagged.filter((t) => t.titleKey).length,
    taggedMenuLabels: menuKeys.length,
  };
  if (!counts.taggedActions || !menuKeys.length)
    counts.taggingUnavailable = vs.tagged?.error ?? 'missing NLS tags';
  const labels = new Map(Object.entries(rs.shortcutLabels).map(([id, label]) => [id, { label }]));
  // _getAllCommands lists editor actions first, followed by palette contributions.
  // Keep every occurrence and compare each to the actual registered label and binding.
  const app = new Map(
    rs.commands.map((d) => [
      d.id,
      {
        label: d.label,
        shortcut: shortcut(d.keybinding),
        titleKey: nlsId(d.titleKey),
        categoryKey: nlsId(d.categoryKey),
      },
    ]),
  );
  const paletteRows = [],
    missingFromPalette = new Set(app.keys());
  for (const action of actions) {
    const { command: id, label, keybinding } = action;
    const probe = mapped.get(JSON.stringify([id, label])) ?? [];
    const left = { label, shortcut: shortcut(keybinding) };
    const right = app.get(id);
    if (probe.length === 1 && probe[0].titleKey) {
      left.titleKey = probe[0].titleKey;
      left.categoryKey = probe[0].categoryKey;
    }
    const delta = right ? Object.keys(left).filter((k) => left[k] !== right[k]) : [];
    const status = !right ? 'missing' : delta.length ? 'different' : !left.titleKey ? 'unverified' : 'same';
    paletteRows.push({ id, status, delta, vs: left, rs: right });
    missingFromPalette.delete(id);
  }
  const tally = (status) => paletteRows.filter((r) => r.status === status).length;
  const palette = {
    counts: {
      same: tally('same'),
      different: tally('different'),
      missing: tally('missing'),
      unverified: tally('unverified'),
      extra: missingFromPalette.size,
    },
    rows: paletteRows,
    extra: [...missingFromPalette],
  };
  const catalog = compareMaps(new Map(actions.map((a) => [a.command, { label: a.label }])), labels, [
    'label',
  ]);
  return {
    counts,
    rows,
    missing: [...reference].filter((id) => !rscode.has(id)),
    palette,
    catalog,
    tagged,
    menuKeys,
  };
}

export function report(vs, rs, table) {
  assert.equal(vs.version, '1.151.1');
  assert(vs.native.length && rs.menus.length && rs.commands.length && table.length);
  const { model, native, ax } = compareMenus(vs, rs),
    commands = compareCommands(vs, rs, table);
  const nls = auditDescriptors(rs, table);
  const notes = [
    'Native covers the Electron application Menu and AX application tree, including separators. It excludes the system Apple menu. Enabled states reflect each captured focus context.',
    'AX compares the live native trees of both applications. Apple menu entries are outside application scope.',
    'The model compares IPC IMenubarData with build_menubar_model. The application and Window menus are platform additions.',
    'The command registry includes extension and private commands. Palette rows preserve editor and palette duplicates from _getAllCommands(false). Catalog compares the last label for each ID with the separate Keyboard Shortcuts label file.',
    'NLS tags come from an isolated renderer reload. Only a unique command ID and exact untagged label link tags to the original capture.',
    'The packaged build exposes context key descriptions but not raw CommandsRegistry metadata.args, source ownership, the full view registry or all inactive menu contributions.',
  ];
  const summary = {
    version: vs.version,
    commit: vs.commit,
    frontmost: { vs: vs.frontmost, vsAX: vs.ax?.frontmost ?? null, rs: rs.native?.frontmost ?? null },
    native: native.counts,
    ax: ax.counts,
    model: model.counts,
    commands: commands.counts,
    palette: commands.palette?.counts,
    catalog: commands.catalog?.counts,
    nls: nls.counts,
    settings: Object.fromEntries(
      Object.entries(Object.groupBy(Object.values(rs.settings ?? {}), (tier) => tier)).map(([tier, keys]) => [
        tier,
        keys.length,
      ]),
    ),
    notes,
  };
  return { summary, native, ax, model, commands, nls };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const flags = process.argv.slice(2);
  assert(flags.every((arg) => ['--strict', '--report'].includes(arg)));
  if (!flags.includes('--report')) await captureRegistry();
  const result = report(
    ...['vs', 'rs', 'nls'].map((name) => JSON.parse(fs.readFileSync(path.join(out, name + '.json'), 'utf8'))),
  );
  writeJson(path.join(out, 'report.json'), result);
  writeJson(path.join(out, 'summary.json'), result.summary);
  console.log(JSON.stringify(result.summary, null, 2));
  const { model, native, ax, commands, palette, catalog, nls } = result.summary;
  if (model.unavailable || commands.unavailable || commands.taggingUnavailable) process.exitCode = 2;
  else if (
    flags.includes('--strict') &&
    ([model, native, ax, palette, catalog].some(
      (c) => c.unavailable || c.missing || c.different || c.extra || c.unverified,
    ) ||
      !commands.stable ||
      nls.missing ||
      nls.different ||
      commands.registered !== commands.shared ||
      commands.rscode !== commands.shared)
  )
    process.exitCode = 1;
}
