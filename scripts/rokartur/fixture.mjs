import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { samples, themes } from './cases.mjs';

export function write(root, name, body) {
  const dest = path.resolve(root, name);
  if (!dest.startsWith(root + path.sep)) throw Error('unsafe fixture path: ' + name);
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  fs.writeFileSync(dest, body);
}
function copy(ws, folder) {
  const list = Object.keys(samples).filter((name) => name.startsWith(folder + '/'));
  if (!list.length) throw Error('Unknown sample ' + folder);
  for (const file of list) write(ws, file.slice(folder.length + 1), samples[file]);
}
function gitWorkspace(ws, complex) {
  const git = (...args) =>
    execFileSync(
      'git',
      [
        '-c',
        'core.hooksPath=/dev/null',
        '-c',
        'commit.gpgsign=false',
        '-c',
        'user.name=Fixture',
        '-c',
        'user.email=fixture@example.invalid',
        ...args,
      ],
      {
        cwd: ws,
        env: { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' },
      },
    );
  if (complex) {
    for (const [f, t] of Object.entries({
      'notes.txt': 'one\ntwo\nthree\nfour\nfive\n',
      'README.md': '# Readme\n',
      'src/main.ts': 'export const a = 1;\n',
      'src/util.ts': 'export const b = 2;\n',
      'a/x/one.txt': 'one\n',
      'b/x/two.txt': 'two\n',
    }))
      write(ws, f, t);
  }
  git('init', '-q', '-b', 'main');
  git('add', '-A');
  git('commit', '-qm', 'Initial');
  if (complex) {
    write(ws, 'notes.txt', 'one\nTWO\nthree\nfour\nfive\nsix\n');
    write(ws, 'src/main.ts', 'export const a = 10;\n');
    git('add', 'src/main.ts');
    write(ws, 'src/main.ts', 'export const a = 100;\n');
    write(ws, 'added.txt', 'new\n');
    fs.unlinkSync(ws + '/src/util.ts');
  } else {
    fs.appendFileSync(ws + '/notes.txt', '\nchanged\n');
    write(ws, 'untracked.txt', 'new\n');
  }
}
export function setup(root, c, side) {
  const ws = root + '/workspace';
  for (const p of [ws, root + '/profile/User', root + '/extensions']) fs.mkdirSync(p, { recursive: true });
  const window = c.window;
  if (window === 'multiroot') {
    copy(ws + '/workspace', 'workspace');
    copy(ws + '/workspace2', 'workspace/docs');
    write(
      ws,
      'multi.code-workspace',
      JSON.stringify({ folders: [{ path: 'workspace' }, { path: 'workspace2', name: 'Second Folder' }] }),
    );
  } else if (window === 'folded') copy(ws, 'folding');
  else if (c.git === 'm21') gitWorkspace(ws, true);
  else {
    if (c.folder !== null) copy(ws, c.folder ?? 'workspace');
    if (c.git || window === 'git') gitWorkspace(ws, false);
  }
  const settings = {
    'editor.accessibilitySupport': 'off',
    'workbench.colorTheme': themes.dark,
    'workbench.experimental.modernUI': true,
    'workbench.startupEditor': 'none',
    'workbench.reduceMotion': 'on',
    'editor.cursorBlinking': 'solid',
    'window.restoreWindows': 'none',
    'chat.disableAIFeatures': true,
    'workbench.secondarySideBar.defaultVisibility': 'hidden',
    'workbench.tips.enabled': false,
    'update.mode': 'none',
    'extensions.autoCheckUpdates': false,
    'extensions.autoUpdate': false,
    'extensions.ignoreRecommendations': true,
    'telemetry.telemetryLevel': 'off',
    'git.openRepositoryInParentFolders': 'never',
    'security.workspace.trust.enabled': false,
    'window.menuStyle': 'custom',
    'terminal.integrated.shellIntegration.enabled': false,
    'terminal.integrated.gpuAcceleration': 'off',
    ...c.settings,
  };
  c.prepare?.({ root, ws, settings, side });
  if (side === 'rs') installTheme(root, settings['workbench.colorTheme']);
  write(root, 'profile/User/settings.json', JSON.stringify(settings));
  write(root, '.zshrc', "PROMPT='$ '\nRPROMPT=''\n");
  if (side === 'vs') {
    const storage = root + '/profile/User/globalStorage';
    fs.mkdirSync(storage, { recursive: true });
    execFileSync('sqlite3', [
      storage + '/state.vscdb',
      "CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB);INSERT INTO ItemTable VALUES ('workbench.activity.showAccounts', 'false');",
    ]);
  }
  return ws;
}

export function environment(root) {
  // Never inherit a developer's terminal init, extensions, access tokens or Git configuration.
  const env = {};
  for (const key of [
    'LANG',
    'PATH',
    'TMPDIR',
    'USER',
    'LOGNAME',
    'SHELL',
    'LC_ALL',
    'TERM',
    '__CF_USER_TEXT_ENCODING',
  ])
    if (process.env[key]) env[key] = process.env[key];
  return {
    ...env,
    HOME: root,
    XDG_CONFIG_HOME: root,
    ZDOTDIR: root,
    GIT_CONFIG_GLOBAL: '/dev/null',
    GIT_CONFIG_NOSYSTEM: '1',
    HTTP_PROXY: 'http://127.0.0.1:1',
    HTTPS_PROXY: 'http://127.0.0.1:1',
    NO_PROXY: 'localhost,127.0.0.1,::1',
  };
}

// Read declarative data only, from the project's pinned MIT checkout.
function installTheme(root, name) {
  const folders = [
    'defaults',
    'defaults',
    'abyss',
    'kimbie-dark',
    'monokai',
    'monokai-dimmed',
    'quietlight',
    'red',
    'solarized-dark',
    'solarized-light',
    'tomorrow-night-blue',
  ];
  const i = Object.values(themes).slice(2).indexOf(name);
  if (i < 0) return;
  const ext = 'theme-' + folders[i];
  const base = path.join(
    process.env.VSCODE_SRC || path.join(os.homedir(), '.cache/rscode/vscode-1.151.1'),
    'extensions',
    ext,
  );
  const dest = root + '/extensions/vscode.' + ext + '/extension';
  fs.mkdirSync(dest, { recursive: true });
  for (const file of ['package.json', 'package.nls.json', 'themes']) {
    const from = path.join(base, file);
    if (file === 'package.nls.json' && !fs.existsSync(from)) continue;
    fs.cpSync(from, path.join(dest, file), { recursive: true });
  }
}
