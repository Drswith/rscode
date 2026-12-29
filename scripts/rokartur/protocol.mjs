// Translate declarative inputs only. Never execute upstream tools or read the system clipboard.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { revision, digest } from './cases.mjs';
const keys = {
  cmd: 'Meta',
  ctrl: 'Control',
  alt: 'Alt',
  option: 'Alt',
  shift: 'Shift',
  return: 'Enter',
  enter: 'Enter',
  escape: 'Escape',
  tab: 'Tab',
  delete: 'Backspace',
  backspace: 'Backspace',
  up: 'ArrowUp',
  down: 'ArrowDown',
  left: 'ArrowLeft',
  right: 'ArrowRight',
  home: 'Home',
  end: 'End',
  space: 'Space',
  '\x60': 'Backquote',
  '\\': 'Backslash',
};
// The upstream reference is captured at 2x. Keep 1x traces replayable on headless displays.
export const scale = Number(process.env.PAIR_SCALE || 2);
assert(scale === 1 || scale === 2, 'PAIR_SCALE must be 1 or 2');
export function makePlan(c) {
  const events = [],
    viewport = [1024, 768];
  let point = [1020, 400];
  for (const [index, s] of c.steps.entries()) {
    const metadata = ['foreground', 'window', 'button', 'modifier', 'shotMain', 'amount', 'locale'];
    const ops = Object.keys(s).filter((k) => !metadata.includes(k) && !(k === 'shot' && s.dragShot));
    assert.equal(ops.length, 1, c.id + ': ' + JSON.stringify(s));
    const [op] = ops,
      value = s[op];
    function add(action, args = {}) {
      events.push({
        seq: events.length,
        index,
        op: action,
        point,
        key: '',
        wait: 0,
        phase: '',
        ...(s.window ? { window: s.window } : {}),
        ...(s.button ? { button: s.button } : {}),
        ...args,
      });
    }
    const shot = () =>
      add('wait', {
        phase: 'shot',
        name: s.shot,
        state: {},
        image: 'vs-' + events.length + '.png',
        ...(s.shotMain ? { window: 'main' } : {}),
      });
    switch (op) {
      case 'key':
      case 'hotkey': {
        const key = [value]
          .flat()
          .map((k) => keys[k] || (/^f\d+$/.test(k) ? k.toUpperCase() : k))
          .join('+');
        add('key', { key });
        break;
      }
      case 'type':
        add('text', { key: value });
        break;
      case 'wait':
        assert(Number.isSafeInteger(value) && value >= 0);
        add('wait', { wait: value });
        break;
      case 'shot':
        shot();
        break;
      case 'click':
      case 'hover':
      case 'rightClick':
      case 'doubleClick':
      case 'scroll':
        point = value;
        add(
          { click: 'click', hover: 'move', rightClick: 'right', doubleClick: 'double', scroll: 'scroll' }[op],
          op === 'scroll'
            ? { key: String(s.amount * 50), notches: s.amount }
            : { modifiers: s.modifier || [] },
        );
        break;
      case 'dragShot': {
        const [x, y, X, Y] = value;
        point = [x, y];
        add('down');
        for (let n = 1; n <= 40; n++) {
          point = [Math.round(x + ((X - x) * n) / 40), Math.round(y + ((Y - y) * n) / 40)];
          add('move', { wait: 100 });
          if (n === 35 && s.shot) shot();
        }
        add('up');
        break;
      }
      case 'restart':
      case 'frame':
      case 'windows':
      case 'launch':
      case 'clipboard':
      case 'refCache':
        add(op, { value, locale: s.locale });
        break;
      default:
        throw Error(c.id + ' unsupported action ' + op);
    }
  }
  const names = events.filter((e) => e.phase === 'shot').map((e) => e.name);
  assert.deepEqual(
    names,
    c.steps.filter((s) => s.shot).map((s) => s.shot),
  );
  return {
    id: c.id,
    source: c.source,
    revision,
    sha256: c.sha256 ?? digest(JSON.stringify(c.steps)),
    viewport,
    ...(scale === 2 ? { scale } : {}),
    ...(c.targets ? { targets: c.targets } : {}),
    ...(c.publisherInputs ? { publisherInputs: c.publisherInputs } : {}),
    ...(c.locale ? { locale: c.locale, packHash: c.packHash } : {}),
    ...(c.pty ? { pty: true } : {}),
    ...(c.menus ? { menus: c.menus } : {}),
    ...(c.settings?.['workbench.productIconTheme'] ? { captureProductIcon: true } : {}),
    openPaths: c.paths ?? ['.'],
    events,
    requirements: [...(c.requirements || [])],
    excluded: c.excluded,
  };
}

// Increment for changes in input delivery or window preparation. Exclude RSCode
// itself so a new build can replay a frozen VS Code trace.
const driver = 3;
const inputs = [
  'fixture.mjs',
  'samples.json',
  'steps/preview.json',
  'steps/image.png',
  ...['package.json', 'theme.json', 'codicon.woff2'].map((f) => 'steps/product-icons/' + f),
].map((f) => digest(readFileSync(new URL(f, import.meta.url))));
export const identity = (c, plan) =>
  digest(
    JSON.stringify([
      driver,
      '1.151.1',
      inputs,
      plan,
      c.settings,
      c.folder,
      c.git,
      c.window,
      c.prepare?.toString(),
    ]),
  );

// A replay file cannot grant itself a shell or change an audited key sequence.
export function verifyPtyPlan(c, plan) {
  const expected = JSON.parse(JSON.stringify(makePlan(c)));
  assert(c.pty && expected.pty && plan.pty && expected.openPaths.includes('.'));
  assert.deepEqual(plan.openPaths, expected.openPaths);
  assert.equal(plan.events.length, expected.events.length);
  for (const [i, event] of expected.events.entries()) {
    const { state, before, missing, wheel, ...actual } = plan.events[i];
    if (event.op === 'restart') delete actual.startupViewport;
    const { state: ignored, ...input } = event;
    assert.deepEqual(JSON.parse(JSON.stringify(actual)), input, 'unexpected PTY input at ' + i);
  }
}
