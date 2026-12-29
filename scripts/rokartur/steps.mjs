// rokartur/rscode port/fixtures/ui-steps. Actions, including held-drag shots, stay intact.
// Startup options come from port/results/{appearance/layout,workbench/windows,extensions/webviews}.md
// and port/notes.md. The default launch is the sample workspace without an editor.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { digest, pinned } from './cases.mjs';
import { publisherInputs } from './publisher.mjs';
import { write } from './fixture.mjs';

const inputs = pinned('steps/ui-steps', 'e3582d8e21907ae4d5de916fa1a2dfe297473a65dd6c4d9ecad9249bc3f3132c');
const asset = path => readFileSync(new URL('./steps/' + path, import.meta.url));
const preview = {
  folder: null,
  prepare({ws}) {
    write(ws, 'preview.md', JSON.parse(asset('preview.json')));
    write(ws, 'image.png', asset('image.png'));
  },
};

// port/tools/ui/product-icons-pair installs a declarative theme in the isolated profile.
export function productIcons({root, side, settings}) {
  const fluent = settings['workbench.productIconTheme'] === 'fluent-icons';
  const dir = fluent ? 'fluent-icons/' : 'product-icons/';
  const names = fluent ? ['package.json', 'theme/fluent-icons.json', 'theme/fluent-icons.ttf'] :
    ['package.json', 'theme.json', 'codicon.woff2'];
  const files = names.map(name => asset(dir + name));
  if (fluent && digest(Buffer.concat(files)) !== '552071b6a2a69bce5e0d9765754d584c8cc406385602ac9cc408b81044828bb1')
    throw Error('Changed Fluent Icons 0.0.19 fixture');
  const {publisher, name, version} = JSON.parse(files[0]);
  const id = publisher + '.' + name;
  const relativeLocation = id + '-' + version;
  const ext = join(root, 'extensions');
  const path = join(ext, relativeLocation);
  const dest = side === 'rs' ? join(path, 'extension') : path;
  names.forEach((file, i) => write(dest, file, files[i]));
  if (side === 'vs') write(ext, 'extensions.json', JSON.stringify([{
    identifier: {id}, version, location: {$mid: 1, scheme: 'file', path}, relativeLocation,
  }]));
}

const options = {
  'layout-positions': {pty:true},
  'activity-badge': {git: true},
  auxiliarybar: {paths: []},
  banner: {settings: {'security.workspace.trust.enabled': true}},
  'custom-document': {
    excluded: 'port/fixtures/extensions/custom-document-tests uses a JS custom editor and backup provider.',
    folder: null,
    prepare({ws}) {
      write(ws, 'a.cdoc', 'a');
    },
  },
  dialogs: {
    settings: {'window.dialogStyle': 'custom'},
    excluded: 'Port Messages: Modal and Save Dialog require port/fixtures/extensions/messages/extension.js.',
  },
  'edge-scrollbar-compact': {
    paths: ['.', 'long.txt'], settings: {'window.density.layout': 'compact'},
    folder: null,
    prepare({ws}) {
      write(ws, 'long.txt', Array.from({length: 400}, (_, i) => 'Line ' + (i + 1)).join('\n'));
    },
  },
  'edge-scrollbar-explorer': {
    settings: {'workbench.sideBar.location': 'right', 'workbench.activityBar.location': 'top'},
    folder: null,
    prepare({ws}) {
      for (let i = 1; i <= 200; i++) write(ws, 'f' + i, '');
    },
  },
  'edge-scrollbar-terminal': {
    settings: {'workbench.panel.defaultLocation': 'right'},
    pty: true,
  },
  'editor-type-reopen': {paths: ['.', 'preview.md'], ...preview},
  'empty-editor-hint': {paths: []},
  'image-carousel': {
    excluded: 'port/fixtures/extensions/image-carousel-pair/extension.js launches an image carousel WebView.',
  },
  'layout-zen': {paths: ['.', 'notes.txt'], settings: {'zenMode.fullScreen': false}},
  'markdown-editor': {
    paths: ['.', 'docs/guide.md'], settings: {'markdown.editor.initialMode': 'edit'},
    excluded: 'The rich Markdown Editor requires the JS custom editor in port/results/extensions/webviews.md.',
  },
  'markdown-preview': {paths: ['.', 'preview.md'], ...preview,
    requirements: ['Compare the workbench and preview placement only. VS Code uses a WebView for the Markdown content.']},
  'media-preview-focus': {
    paths: ['.', 'image.png'], ...preview,
    requirements: ['A Shift key alone does not reproduce the original macOS background-to-foreground window transition.'],
  },
  'media-preview': {paths: ['.', 'image.png'], ...preview},
  messages: {
    excluded: 'port/fixtures/extensions/messages/extension.js registers Port Messages with PORT_MESSAGES=info,status,windowProgress,decorations.',
  },
  'product-icons': {settings: {'workbench.productIconTheme': 'fixture-icons'}, prepare: productIcons},
  'screen-reader-detection': {
    settings: {'editor.accessibilitySupport': 'auto'},
    requirements: ['Needs macOS AXManualAccessibility or AXEnhancedUserInterface activation, as in port/notes.md.'],
  },
  'show-tabs': {
    paths: ['.', 'notes.txt'], settings: {'workbench.editor.showTabs': 'single'},
    requirements: ['The upstream title shot omits its launch options. This run uses notes.txt and single-tab mode.'],
  },
  'simple-browser': {
    excluded: 'port/fixtures/extensions/simple-browser-pair/extension.js launches a WebView and local HTTP server.',
  },
  'tab-colors': {
    paths: ['.', 'README.md'],
    settings: {'workbench.colorCustomizations': {
      'tab.activeBorderTop': '#ff0000', 'tab.border': '#00ff00', 'tab.activeBorder': '#0000ff',
    }},
  },
  'trusted-publisher': {
    publisherInputs,
    requirements: ['Reference uses isolated Open VSX metadata. Compare the RSCode picker before attributing a missing trust prompt.'],
  },
  'webview-devtools': {
    paths: ['.', 'preview.md'], ...preview,
    excluded: 'Open Webview Developer Tools requires an embedded WebView inspector (port/results/extensions/webviews.md).',
  },
  'webview-panel-restore': {...preview,
    requirements: ['Compare the editor groups across restart and reload. Embedded WebView contents are outside ADR-0002.']},
  welcome: {paths: [], settings: {'workbench.startupEditor': 'welcomePage'}},
};
for (const n of [1, 2, 3, 4]) options['dnd-' + n] = {settings: {'workbench.activityBar.location': 'top'}};

export function stepCases() {
  return Object.entries(inputs).map(([file, {sha256, steps}]) => {
    const name = file.slice(0, -5);
    return {
      id: 'steps/' + name, source: 'port/fixtures/ui-steps/' + file, sha256, steps,
      paths: ['.'], settings: {}, requirements: [], ...options[name],
    };
  });
}
