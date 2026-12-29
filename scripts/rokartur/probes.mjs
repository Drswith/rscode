// ref-hover and ref-contextmenu from rokartur/rscode edb1012d. Resolve each
// target in the live reference, then replay its recorded logical point on CPU.
import assert from 'node:assert/strict';
import { themes } from './cases.mjs';

const status = (id) => '.statusbar-item[id="status.' + id + '"]';
const icons = (name) => '.part.activitybar .codicon-' + name;
const title = (name) => '.part.titlebar .codicon-' + name;
const tab = '.part.editor .tabs-container .tab';
const groups = {
  activity: {
    explorer: icons('explorer-view-icon'), search: icons('search-view-icon'),
    scm: '.part.activitybar .action-label[aria-label^="Source Control"]',
    run: icons('run-view-icon'), extensions: icons('extensions-view-icon'), manage: icons('settings-view-bar-icon'),
  },
  title: {
    back: title('arrow-left'), forward: title('arrow-right'), command: '.part.titlebar .command-center-quick-pick',
    layout: title('configure-layout-icon'), primary: title('panel-left'),
    panel: title('panel-layout-icon-off'), secondary: title('auxiliarybar-right-off-layout-icon'),
  },
  status: {
    remote: status('host'), problems: status('problems'), selection: status('editor.selection'),
    indentation: status('editor.indentation'), encoding: status('editor.encoding'), eol: status('editor.eol'),
    language: status('editor.mode'), notifications: status('notifications'),
  },
  resources: {
    tab, close: tab + ' .tab-actions', folder: { row: 'src' }, file: { row: 'notes.txt' },
    twistie: { row: 'src', child: '.monaco-tl-twistie' },
    trailing: { row: 'src', edge: 'right' },
  },
};
const menus = {
  explorer: { file: { row: 'notes.txt', edge: 'left' }, folder: { row: 'src', edge: 'left' },
    readme: { row: 'README.md', edge: 'left' }, empty: { empty: true } },
  chrome: {
    editor: { selector: '.part.editor .monaco-editor .view-lines', edge: 'left' },
    tab: { selector: tab, edge: 'left' }, titlebar: { selector: '.part.titlebar', edge: 'three-quarter' },
    title: { selector: '.part.titlebar .window-title', edge: 'left' },
  },
  roots: { primary: { row: 'workspace', edge: 'left' }, second: { row: 'Second Folder', edge: 'left' }, empty: { empty: true } },
};

export function probeCases() {
  const result = [];
  for (const theme of ['dark', 'light', 'hc', 'hclight']) {
    for (const [mode, sets] of [['hover', groups], ['contextmenu', menus]]) {
      for (const [name, targets] of Object.entries(sets)) {
        const steps = [{ wait: 5000 }];
        for (const target of Object.keys(targets)) {
          const shot = (phase) => ({ shot: target + '-' + phase });
          if (mode === 'hover') {
            steps.push({ hover: [1020, 400] }, { wait: 1000 }, { hover: target },
              { wait: 1200 }, shot('early'), { wait: 800 }, shot('shown'),
              { hover: [1020, 400] }, { wait: 100 }, shot('leaving'), { wait: 200 }, shot('left'));
          } else {
            steps.push({ key: 'escape' }, { wait: 300 }, shot('closed'), { rightClick: target },
              { wait: 400 }, shot('open'), { hover: 'first-enabled' }, { wait: 300 }, shot('hover'),
              { key: 'down' }, { wait: 200 }, shot('key'), { key: 'escape' }, { wait: 300 });
          }
        }
        result.push({
          id: ['probe',mode,name,theme].join('/'), source: 'port/tools/reference/ref-' + mode,
          settings: { 'workbench.colorTheme': themes[theme] }, targets, steps,
          ...(name === 'roots' ? { window: 'multiroot', paths: ['multi.code-workspace'] } : { paths: ['.', 'notes.txt'] }),
        });
      }
    }
  }
  return result;
}

function locate(spec) {
  const rows = [...document.querySelectorAll('.explorer-folders-view .monaco-list-row')];
  let element;
  if (spec.empty) element = rows.at(-1);
  else if (spec.row) {
    const row = rows.find((el) => el.querySelector('.label-name')?.textContent === spec.row);
    element = spec.child ? row?.querySelector(spec.child) : row;
  } else if (spec.token) {
    for (const line of document.querySelectorAll('.part.editor .view-lines .view-line')) {
      const nodes = document.createTreeWalker(line, NodeFilter.SHOW_TEXT);
      for (let n; (n = nodes.nextNode());) {
        const at = n.data.indexOf(spec.token);
        if (at < 0) continue;
        element = document.createRange();
        element.setStart(n, at);
        element.setEnd(n, at + spec.token.length);
        break;
      }
    }
  } else if (spec.contains) {
    element = [...document.querySelectorAll(spec.selector)].find((row) => row.innerText.includes(spec.contains));
  } else {
    element = document.querySelector(spec.selector || spec);
  }
  if (!element) throw Error('missing reference target ' + JSON.stringify(spec));
  const { x, y, width, height } = element.getBoundingClientRect();
  if (!width || !height) throw Error('empty target ' + JSON.stringify(spec));
  return [x,y,width,height];
}

export function pointFor([x, y, w, h], spec) {
  assert([x,y,w,h].every(Number.isFinite) && w > 0 && h > 0, 'invalid target box');
  const dx = spec.empty || spec.edge === 'left' ? 40 : spec.edge === 'right' ? w - 4 :
    spec.edge === 'three-quarter' ? w * 0.75 : spec.first ? 20 : w / 2;
  const pt = [Math.round(x + dx), Math.round(y + (spec.empty ? h + 30 : h / 2))];
  assert(pt[0] >= 0 && pt[0] < 1024 && pt[1] >= 0 && pt[1] < 768, 'target outside viewport: ' + pt);
  return pt;
}

const pointer = (e) => ['move', 'right', 'click', 'double'].includes(e.op);
export async function resolveTarget(page, targets, e, previous) {
  e.targetName = e.point;
  if (pointer(e)) {
    const first = e.targetName === 'first-enabled';
    const spec = first ? { first } : targets[e.targetName];
    e.targetBox = first ? previous.state?.menuDetails?.[0]?.entries
      .find((item) => !item.separator && !item.disabled)?.action?.box : await page.evaluate(locate,spec);
    if (!e.targetBox) throw Error('no enabled reference menu item after ' + previous.name);
    e.point = pointFor(e.targetBox, spec);
  } else e.point = previous.point;
}

export function verifyTarget(targets, expected, event, previous) {
  assert.equal(event.targetName, expected.point, 'changed target');
  if (pointer(event)) {
    const spec = event.targetName === 'first-enabled' ? { first: true } : targets[event.targetName];
    assert(spec, 'unknown target');
    assert.deepEqual(event.point, pointFor(event.targetBox, spec));
    if (spec.first) assert.deepEqual(event.targetBox, previous.state.menuDetails[0].entries
      .find((item) => !item.separator && !item.disabled).action.box);
  } else assert.deepEqual(event.point, previous.point);
}
