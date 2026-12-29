// Launch contexts adapted from port/tools/ui, port/results, port/notes.md and port/fixtures.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { digest, namedFolder, pinned, pixelCases, raw, samples } from './cases.mjs';
import { productIcons, stepCases } from './steps.mjs';
import { write } from './fixture.mjs';
import { languagePack } from './languages.mjs';
import { publisherInputs } from './publisher.mjs';

const file = ['.', 'notes.txt'];
const multi = { window: 'multiroot', paths: ['multi.code-workspace'] };
const js = 'ADR-0002: no JS extension host. Requires ';
const web = 'ADR-0002: no embedded WebView. Requires ';
const menus = 'd3a903354a1335032ae8a6d4e032c995fcb5086dfbdfc3327c14cc2da447da1d';

// Reuse only contributes.commands and contributes.menus, never load extension.js.
function menuFixture({ root, side }) {
  const { main, activationEvents, ...pkg } = pinned('steps/menus', menus);
  const ext = path.join(root, 'extensions');
  const relativeLocation = 'port.menus-0.0.1';
  const dir = path.join(ext, relativeLocation);
  write(dir, side === 'vs' ? 'package.json' : 'extension/package.json', JSON.stringify(pkg));
  if (side === 'vs') write(ext, 'extensions.json', JSON.stringify([{
    identifier: { id: 'port.menus' }, version: pkg.version,
    location: { $mid: 1, scheme: 'file', path: dir }, relativeLocation,
  }]));
}

// Every invocation runs inside a fresh setup() workspace. Never inherit a caller's
// GIT_DIR, hooks, signing policy or identity when constructing the SCM scenarios.
function initialCommit(ws) {
  const git = (...args) =>
    execFileSync('git', ['-c', 'core.hooksPath=/dev/null', ...args], {
      cwd: ws,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
      env: {
        PATH: process.env.PATH,
        HOME: ws,
        GIT_CONFIG_GLOBAL: '/dev/null',
        GIT_CONFIG_NOSYSTEM: '1',
        GIT_AUTHOR_NAME: 'Fixture',
        GIT_COMMITTER_NAME: 'Fixture',
        GIT_AUTHOR_EMAIL: 'fixture@example.invalid',
        GIT_COMMITTER_EMAIL: 'fixture@example.invalid',
        GIT_AUTHOR_DATE: '2025-01-01T00:00:00Z',
        GIT_COMMITTER_DATE: '2025-01-01T00:00:00Z',
      },
    }).trimEnd();
  git('init', '--template=', '-q', '-b', 'main');
  git('add', '-A');
  git('commit', '-qm', 'Initial');
  return git;
}

function pair(name) {
  const c = { paths: ['.'], settings: {}, requirements: [] };
  const needs = (note) => c.requirements.push(note);
  if (/^(bugs\/top-activity-icons|m11\/activity-focus)/.test(name))
    c.settings['workbench.activityBar.location'] = 'top';
  if (
    /^(dialogs|editor-window-f6|corners\/workbench|m11\/(auxiliary-windows|editor-menus|editor-window-compact-lock|layout-density|manage-menu|status-backgrounds)|m12\/(click-below|compare-saved|timeline|terminal-editor|terminal-pickers)|m14\/|m29\/(find-match|switch-layout|always-on-top)|m33\/(panel|named-layouts-menu)|menus\/(editor-title-run|title-bar|view-container-title)|new-window)/.test(
      name,
    )
  )
    c.paths = file;
  if (/(m8\/breadcrumbs-pickers|m8\/inlay-hint-wrap|menus\/editor-title-run|m21\/git-diff-title)/.test(name))
    c.paths = ['.', 'src/main.ts'];
  if (/^m11\/scm-(panes|graph-refs|history-item-refs)$/.test(name)) {
    c.prepare = ({ ws }) => {
      const git = initialCommit(ws);
      fs.appendFileSync(path.join(ws, 'notes.txt'), '\nSecond revision\n');
      git('commit', '-qam', 'Update notes');
      if (name === 'm11/scm-graph-refs') git('tag', 'v1.0');
      if (name === 'm11/scm-history-item-refs') git('branch', 'feature');
      fs.appendFileSync(path.join(ws, 'notes.txt'), 'Uncommitted change\n');
    };
  } else if (/(m11\/scm-|m12\/timeline)/.test(name)) c.git = true;
  if (name === 'm14/quick-diff-peek') {
    c.folder = null;
    c.paths = ['.', 'a.txt'];
    c.prepare = ({ ws }) => {
      const lines = Array.from({ length: 30 }, (_, i) => 'line ' + (i + 1) + '\n');
      write(ws, 'a.txt', lines.join(''));
      initialCommit(ws);
      lines[9] = 'LINE 10\n';
      lines.splice(11, 1);
      write(ws, 'a.txt', lines.join(''));
    };
  }
  if (/^m21\/(scm-view|explorer-merge|git-diff-title|remove-folder-task)/.test(name)) c.git = 'm21';
  if (name === 'm21/remove-folder-task')
    needs('Requires an active background task in a multi-folder workspace');
  if (name === 'corners/workbench' || name === 'm33/panel') c.pty = true;
  if (name === 'corners/workbench') c.paths = ['.', 'src/main.ts'];
  if (name === 'm21/multi-diff-toolbar' || name === 'menus/multi-diff-content') c.paths = file;
  if (name === 'm12/workspace-folders') Object.assign(c, multi);
  if (/wrap-tabs|wrap-add-tab/.test(name)) {
    c.folder = 'wrap-tabs';
    c.paths = [
      '.',
      ...Object.keys(samples)
        .filter((k) => k.startsWith('wrap-tabs/'))
        .map((k) => k.slice(10)),
    ];
    c.settings['workbench.editor.wrapTabs'] = true;
  }
  if (/modern-color-icons|m21\/(add-tab-menu|wrap-)|bugs\/pill-tabs/.test(name))
    Object.assign(c.settings, {
      'workbench.colorTheme': 'Dark 2026',
      'workbench.experimental.modernUI': true,
    });
  if (name.endsWith('/modern-color-icons')) c.settings['workbench.iconTheme'] = 'vscode-modern-color-icons';
  if (name === 'bugs/pill-tabs') c.settings['workbench.experimental.modernUIEditorTabStyle'] = 'pill';
  if (name === 'm21/add-tab-menu') c.paths = ['.', 'README.md'];
  if (name === 'm21/add-tab-menu' || name === 'm21/wrap-add-tab')
    c.settings['workbench.editor.newTabButton'] = true;
  if (name === 'm29/switch-layout' || name === 'm33/named-layouts-menu')
    c.settings['workbench.namedLayouts.enabled'] = true;
  if (name === 'm33/named-layouts-menu') c.settings['workbench.experimental.modernUI'] = true;
  if (/split-settings/.test(name))
    Object.assign(c.settings, {
      'workbench.settings.useSplitJSON': true,
      'workbench.editor.useModal': 'off',
    });
  if (/trust-/.test(name)) c.settings['security.workspace.trust.enabled'] = true;
  if (/user-tasks|task-presentation/.test(name)) {
    c.paths = file;
    c.pty = true;
    c.userTasks = true;
    c.prepare = ({ root }) =>
      write(
        root,
        'profile/User/tasks.json',
        samples['user-tasks/' + (name.includes('presentation') ? 'presentation' : 'tasks') + '.json'],
      );
  }
  if (/^(icons\/(seti|activity-bar-menu)|m12\/icons)$/.test(name)) {
    c.folder = 'seti-files';
    Object.assign(c, namedFolder(c.folder));
  }
  if (name === 'm12/tab-scroll') {
    c.folder = null;
    c.settings['workbench.editor.enablePreview'] = false;
    c.settings['workbench.editor.pinnedTabSizing'] = 'shrink';
    c.prepare = ({ ws }) => {
      for (let i = 1; i <= 9; i++) write(ws, 'a0' + i + '-long-filename.txt', '');
    };
  }
  if (name === 'm12/open-editors') c.paths = file;
  if (name === 'm12/pinned-tab-sizing') c.settings['workbench.editor.pinnedTabSizing'] = 'compact';
  if (name === 'm12/editor-placeholders') {
    c.prepare = ({ ws }) => {
      write(ws, 'a.bin', Buffer.alloc(1024));
      write(ws, 'large.txt', 'abc\n'.repeat(500000));
      write(ws, 'locked.txt', 'locked');
      fs.chmodSync(ws + '/locked.txt', 0);
    };
    c.settings['workbench.editorLargeFileConfirmation'] = 1;
  }
  if (name === 'm8/modal-all' || name === 'm33/modal-link') c.settings['workbench.editor.useModal'] = 'all';
  if (name === 'm33/modal-link')
    c.prepare = ({ ws }) => write(ws, 'links.md', '# Links\n\n[Guide](docs/guide.md)\n');
  if (name === 'm33/fit-tab') c.settings['workbench.editor.tabSizing'] = 'fit';
  if (name === 'm8/scrollbar-hover') {
    c.folder = null;
    c.paths = ['.', 'strings.ts'];
    c.settings['editor.scrollbar.verticalScrollbarSize'] = 30;
    c.settings['editor.scrollbar.horizontalScrollbarSize'] = 24;
    c.prepare = ({ ws }) => {
      const source = process.env.VSCODE_SRC || path.join(os.homedir(), '.cache/rscode/vscode-1.151.1');
      const bytes = fs.readFileSync(path.join(source, 'src/vs/base/common/strings.ts'));
      if (digest(bytes) !== 'acb3e1c043ff130bc0da8009cf44be7789f5f6b25d3e7b22fd1be6ec94ae75e0')
        throw Error('Expected Code - OSS 1.151.1 strings.ts');
      write(ws, 'strings.ts', bytes);
    };
  }
  if (name === 'm11/watermark-tips') {
    c.paths = [];
    c.settings['workbench.tips.enabled'] = true;
  }
  if (name === 'm11/editor-type-image') {
    c.paths = ['.', 'image.png'];
    c.prepare = ({ ws }) =>
      write(ws, 'image.png', fs.readFileSync(new URL('./steps/image.png', import.meta.url)));
  }
  if (name === 'm11/status-backgrounds')
    needs('Requires port/fixtures/extensions/messages with PORT_MESSAGES=backgrounds');
  if (name === 'statusbar-hover') {
    c.settings['workbench.colorTheme'] = 'Default High Contrast';
    needs('PORT_MESSAGES=status extension supplies the plain and colored entries');
  }
  if (name === 'm8/inlay-hint-wrap') needs('Requires the inlay-hint provider and wrapping fixture');
  if (name === 'contributed-panes') c.excluded = js + 'contributed-panes/extension.js';
  if (name === 'debug/extension-host') c.excluded = js + 'the extension-development host';
  if (name === 'debug/visualizer') c.excluded = js + 'debug-visualizer-pair';
  if (/^(debug\/|m16\/)/.test(name)) {
    c.folder = 'debug-node';
    // The first F9 precedes Quick Open app.js (port/results/appearance/icons.md).
    if (
      /^debug\/(call-stack-menu|hover-find|toolbar|unverified-breakpoints|variables-menu)$/.test(name) ||
      name === 'm16/inline-coverage'
    )
      c.paths = ['.', 'math.test.js'];
    if (/^m16\/(breakpoint|repl-completions)$/.test(name)) c.paths = ['.', 'app.js'];
    if (name === 'debug/memory')
      needs('Requires ms-vscode.hexeditor 1.11.1 from Open VSX for the memory editor');
    if (/coverage/.test(name)) c.excluded = js + 'tests-provider coverage controller';
  }
  if (name === 'm25/memfs-explorer') c.excluded = js + 'memfs provider';
  if (name === 'm17/webview-context' || name.startsWith('m17/video-'))
    c.excluded = web + 'WebView context or full-screen playback';
  if (/^m17\/(interactive|notebook)/.test(name)) {
    c.folder = 'notebooks';
    if (name.startsWith('m17/interactive-')) {
      c.settings['replPair.open'] = 'interactive';
      needs('Requires the echo kernel from port/fixtures/extensions/repl-pair');
    }
    if (name === 'm17/interactive-restart' || name === 'm17/notebook-restore')
      c.settings['window.restoreWindows'] = 'all';
    if (name.endsWith('cli')) c.paths = ['.', 'sample.ipynb'];
    needs('Notebook serializer, kernel and output renderer are required');
  }
  if (/pdf-/.test(name)) c.excluded = web + 'the upstream PDF WebView viewer';
  if (/markdown-editor|markdown-snippet|mermaid-edit/.test(name))
    c.excluded = web + 'the rich Markdown editor with HTML content providers';
  if (name === 'm21/comment-floating' || name === 'm33/comment-long-draft') {
    c.folder = 'language-features';
    c.paths = ['.', 'a.ts'];
    c.settings['comments.thread.experimental.style'] = 'floating';
    needs('Requires JS extension port/fixtures/extensions/comments');
  }
  if (
    (name.startsWith('menus/') && name !== 'menus/extension-theme') ||
    name === 'm21/multi-diff-toolbar' ||
    name === 'm29/multi-diff-cards'
  ) {
    c.menus = menus;
    if (name.includes('multi-diff') || name.includes('inline-completions'))
      needs('Declarative menu entries only. The multi-diff opener and inline completion provider require extension.js.');
  }
  if (name === 'm29/multi-diff-cards') {
    c.folder = 'ui-pair/m29/multi-diff';
    c.settings['multiDiffEditor.experimental.variant'] = 'cards';
  }
  if (/^menus\/(modal-editor-title|diff-gutter-selection|inline-completions-toolbar)$/.test(name))
    c.paths = file;
  if (name === 'menus/merge-result-title') {
    c.folder = null;
    c.paths = ['.', 'a.txt'];
    c.prepare = ({ ws }) => {
      write(ws, 'a.txt', 'base\n');
      const git = initialCommit(ws);
      write(ws, 'a.txt', 'incoming\n');
      git('add', 'a.txt');
      const incoming = git('commit-tree', git('write-tree'), '-p', 'HEAD', '-m', 'Incoming');
      write(ws, 'a.txt', 'current\n');
      git('commit', '-qam', 'Current');
      try {
        git('merge', '--no-commit', incoming);
      } catch (error) {
        if (error.status !== 1) throw error;
      }
      if (git('status', '--porcelain') !== 'UU a.txt') throw Error('Expected a merge conflict in a.txt');
    };
  }
  if (name === 'icons/product-icons') {
    c.settings['workbench.productIconTheme'] = 'fluent-icons';
    c.prepare = productIcons;
  }
  if (/icons\/remote/.test(name)) needs('Remote authority and left remote indicator');
  if (name === 'm12/terminal-editor-restore') {
    c.pty = true;
    needs('PTY session persistence across process restart');
  }
  if (c.menus) {
    const prepare = c.prepare;
    c.prepare = (ctx) => {
      prepare?.(ctx);
      menuFixture(ctx);
    };
  }
  if (
    name === 'new-window' ||
    name === 'dialogs' ||
    name === 'editor-window-f6' ||
    name.includes('auxiliary-windows') ||
    name.includes('editor-window-compact-lock') ||
    name === 'm11/editor-menus'
  )
    needs('Native sheet or secondary window cannot be represented as a single cpui-test surface');
  return c;
}

function extra(id) {
  const [folder, name] = id.split('/');
  const c = { folder, paths: ['.'], settings: {}, requirements: [] };
  const needs = (note) => c.requirements.push(note);
  const provider = (dir) => needs('Requires JS extension port/fixtures/extensions/' + dir);
  const main = () => {
    c.folder = 'workspace';
    c.paths = ['.', 'src/main.ts'];
  };
  if (folder === 'language-features') {
    const kind = name.replace('steps-', '');
    // Keep the nested workspace roots: VS Code scopes settings and schemas to the open folder.
    const subfolder = {
      manifest: ['manifest', 'package.json'],
      semantic: ['semantic', 'f.ts'],
      json: ['settings', '.vscode/settings.json'],
      'problems-fix': ['quickfix', 'e.ts'],
      'goto-error': ['quickfix', 'e.ts'],
      'snippets-schema': ['snippets', '.vscode/a.code-snippets'],
    }[kind];
    if (subfolder) {
      c.folder += '/' + subfolder[0];
      c.paths = ['.', subfolder[1]];
    } else if (kind === 'keybindings') {
      c.folder = null;
      c.paths = [];
    } else if (kind === 'main' || kind === 'codelens') main();
    else
      c.paths = [
        '.',
        { css: 'b.css', html: 'a.html', ghost: 'a.html', php: 'c.php', paste: 'd.md', links: 'd.md' }[kind] ||
          'a.ts',
      ];
    if (kind === 'codelens')
      c.prepare = ({ ws }) =>
        write(
          ws,
          '.vscode/settings.json',
          JSON.stringify({
            'typescript.referencesCodeLens.enabled': true,
            'typescript.implementationsCodeLens.enabled': true,
          }),
        );
    if (kind === 'color')
      Object.assign(c.settings, {
        'typescript.inlayHints.variableTypes.enabled': true,
        'typescript.inlayHints.parameterNames.enabled': 'all',
      });
    if (kind === 'ghost') {
      c.settings['emmet.useInlineCompletions'] = true;
      needs('Requires the Emmet inline completion provider');
    }
    if (kind === 'types') provider('type-hierarchy');
    if (/^(comment|thread|multi-diff-edit|diff-original-find)/.test(kind)) provider('comments');
    // port/fixtures/extensions/comments/extension.js opens the diff on activation.
    const diff = {
      'comment-diff': 'modified',
      'comment-diff-modified': 'modified',
      'comment-diff-original': 'original',
      'comment-diff-multi': 'multi',
      'diff-original-find': 'original',
      'multi-diff-edit': 'multi',
    }[kind];
    if (diff) c.settings['portComments.openDiff'] = diff;
    if (diff || kind === 'comment-floating' || kind === 'comment-reactions')
      c.settings['comments.thread.experimental.style'] = 'floating';
  }
  if (folder === 'extensions') {
    c.folder = 'workspace';
    if (name === 'ui-refactor-preview') {
      main();
      provider('refactor-preview');
    }
    if (name.startsWith('ui-tree-')) provider(name.slice(3));
    if (name === 'ui-localized-workbench') {
      c.paths = file;
      Object.assign(c, languagePack('nb'));
    }
    if (name === 'ui-recommendations') {
      c.settings['extensions.ignoreRecommendations'] = false;
      c.prepare = ({ ws }) =>
        write(
          ws,
          '.vscode/extensions.json',
          JSON.stringify({
            recommendations: ['redhat.vscode-yaml', 'rust-lang.rust-analyzer'],
          }),
        );
    }
    if (['ui-view', 'ui-recommendations'].includes(name))
      needs('Requires a reference configured for Open VSX and live gallery results; runner is offline');
    if (name === 'ui-display-language') c.publisherInputs = publisherInputs;
  }
  if (folder === 'problems') c.paths = ['.', 'bad.json'];
  if (folder === 'references-view') {
    if (name === 'steps-hierarchies') {
      c.folder = 'language-features';
      c.paths = ['.', 'a.ts'];
      provider('type-hierarchy');
    } else main();
    needs('Needs the TypeScript reference provider');
  }
  if (folder === 'preferences') main();
  if (folder === 'custom-editor-diff') {
    c.folder = 'workspace';
    c.paths = ['.', 'README.md'];
    c.settings['workbench.editorAssociations'] = { '*.md': 'vscode.markdown.preview.editor' };
    c.excluded = web + 'the vscode.markdown.preview.editor custom diff';
  }
  if (folder === 'terminal') {
    c.pty = true;
    if (name === 'steps-terminal') {
      c.settings['terminal.integrated.shellIntegration.enabled'] = true;
      // "source osc" emits the OSC 99 toast from port/results/workbench/terminal.md.
      c.prepare = ({ ws }) => write(ws, 'osc', "printf '\\e]99;i=1:a=report;Hello\\e\\\\'\n");
    }
  }
  return c;
}
// Keep the recorded coordinates intact. These additional runs test the intended
// control when the same screen point hits the wrong widget in 1.151.1.
export function debugHits() {
  const configs = {
    'call-stack-menu': { frame: '.debug-call-stack .stack-frame .expression' },
    'hover-find': { numbers: { token: 'numbers' } },
    'lazy-variable': { box: { token: 'box' }, eye: '.debug-hover-widget .lazy-button.codicon-eye' },
    'variables-menu': {
      scope: '.debug-variables .monaco-tl-twistie',
      variable: { selector: '.debug-variables .monaco-list-row', contains: 'numbers' },
      header: '.pane:has(.debug-variables) .pane-header',
      numbers: { token: 'numbers' },
      watch: { selector: '.debug-watch .monaco-list-row', contains: 'numbers' },
    },
  };
  return Object.entries(configs).map(([name, targets]) => {
    const id = 'ui-pair/debug/' + name;
    const steps = structuredClone(raw[id].steps);
    if (name === 'variables-menu') {
      const before = steps.findIndex((s) => s.rightClick);
      steps.splice(before, 0, { click: 'scope' }, { wait: 500 });
    }
    const names = Object.keys(targets).filter((key) => key !== 'scope');
    for (const step of steps) {
      for (const op of ['click', 'doubleClick', 'rightClick', 'hover'])
        if (op in step && typeof step[op] !== 'string') step[op] = names.shift();
    }
    if (names.length) throw Error('unexpected debug actions in ' + name);
    return { ...pair('debug/' + name), id: 'debug-hit/' + name, steps, targets,
      source: 'port/fixtures/' + id + '.json' };
  });
}

export function cases() {
  const inputs = Object.entries(raw).map(([id, data]) => ({
    id,
    ...data,
    source: 'port/fixtures/' + id + '.json',
    ...(id.startsWith('ui-pair/') ? pair(id.slice(8)) : extra(id)),
  }));
  // port/results/appearance/layout-density.md runs the same steps in both modes.
  const density = inputs.find((c) => c.id === 'ui-pair/m11/layout-density');
  inputs.push({ ...density, id: density.id + '-compact',
    settings: { ...density.settings, 'window.density.layout': 'compact' } });
  const localized = inputs.find((c) => c.id === 'extensions/ui-localized-workbench');
  inputs.push({ ...localized, id: localized.id + '-pl', ...languagePack('pl') });
  const steps = stepCases();
  return [...inputs, ...steps, ...pixelCases()];
}
