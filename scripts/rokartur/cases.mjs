// Inputs from rokartur/rscode, adapted for the 1.151.1 driver. See NOTICE.txt.
import { mkdirSync, readdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createHash } from 'node:crypto';
import assert from 'node:assert/strict';

// The scripts also run from Git hooks. Never let inherited worktree/index
// variables redirect a fixture commit into the caller's repository.
export function isolateFixtureGit(env) {
  for (const key of Object.keys(env)) if (key.startsWith('GIT_')) delete env[key];
}

export const revision = 'edb1012db1568dacd019ace713bf8994a307dcd4';
export const digest = (data) => createHash('sha256').update(data).digest('hex');
export function pinned(name, sha) {
  const bytes = readFileSync(new URL(name + '.json', import.meta.url));
  assert.equal(digest(bytes), sha, 're-import and audit ' + name);
  return JSON.parse(bytes);
}
export const samples = pinned('samples', '540735924cce95a7e5b6890dc4a0369d7eecbecdd68155fc9749c912e6dc2702');
export const raw = pinned('scenarios', '252c340cb836f5ffe63f52fac7ef1f6f21c71a790d2f2a7deb25d3e1fa7c3680');
export const themes = {
  dark: 'Default Dark Modern',
  light: 'Default Light Modern',
  hc: 'Default High Contrast',
  hclight: 'Default High Contrast Light',
  abyss: 'Abyss',
  kimbie: 'Kimbie Dark',
  monokai: 'Monokai',
  dimmed: 'Monokai Dimmed',
  quiet: 'Quiet Light',
  red: 'Red',
  sdark: 'Solarized Dark',
  slight: 'Solarized Light',
  tnb: 'Tomorrow Night Blue',
};
const folder = ['.'],
  file = ['.', 'notes.txt'];
const keys = (...values) =>
  values.flatMap((k) => [typeof k === 'string' ? { key: k } : { hotkey: k }, { wait: 120 }]);
const split = keys(['cmd', '\\']);
// Preserve the upstream folder name in the Explorer, breadcrumbs and title.
export function namedFolder(name, file) {
  assert(['gitspace', 'folding', 'seti-files'].includes(name));
  return {
    paths: file ? [name, name + '/' + file] : [name],
    prepare({ ws }) {
      const entries = readdirSync(ws);
      const dir = join(ws, name);
      mkdirSync(dir);
      for (const entry of entries) renameSync(join(ws, entry), join(dir, entry));
      if (name === 'gitspace')
        writeFileSync(join(dir, 'notes.txt'), samples['workspace/notes.txt'] + 'changed\n');
    },
  };
}

export function pixelCases() {
  // port/tools/ui/pixel-check (including all optional windows and themes).
  const windows = {
    empty: [[]],
    folder: [folder],
    file: [file],
    main: [['.', 'src/main.ts']],
    multiroot: [['multi.code-workspace']],
    git: [file],
    folded: [
      ['.', 'long.py'],
      keys(['cmd', 'down'], 'up', ['alt', 'cmd', '['], ...Array(12).fill('up'), ['alt', 'cmd', '[']),
    ],
    find: [file, keys(['cmd', 'f'], 't', 'h', 'e')],
    quickopen: [file, keys(['cmd', 'p'])],
    split: [file, split],
    panel: [file, [...split, ...keys(['cmd', 'j'])]],
    chord: [file, keys(['cmd', 'k'])],
    titlebar: [file, [], { 'window.commandCenter': false }],
  };
  return Object.entries(windows).flatMap(([window, [paths, actions = [], settings = {}]]) =>
    Object.entries(themes).map(([theme, color]) => ({
      id: 'pixel/' + window + '/' + theme,
      source: 'port/tools/ui/pixel-check',
      paths,
      ...(window === 'folded' ? namedFolder('folding', 'long.py') :
        window === 'git' ? namedFolder('gitspace', 'notes.txt') : {}),
      window,
      ...(window === 'panel' ? {pty: true} : {}),
      settings: { ...settings, 'workbench.colorTheme': color },
      steps: [
        { wait: 5000 },
        ...actions,
        { wait: window === 'chord' ? 100 : 500 },
        { shot: window + '-' + theme },
      ],
    })),
  );
}
