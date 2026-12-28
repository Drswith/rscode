// Executed in the isolated Electron renderer via a Playwright JSHandle.
export function inspector() {
  const selectors = [
    'button,a,input,textarea,select,summary,[contenteditable=true],[tabindex],[aria-haspopup]',
    '[role=button],[role=link],[role=tab],[role=treeitem],[role=option],[role=checkbox]',
    '[role=menuitem],[role=switch],[role=slider],[role=combobox],[role=separator]',
    '.action-label,.monaco-custom-toggle,.monaco-list-row,.monaco-sash,.slider,.pane-header',
    '.monaco-tl-twistie,.monaco-breadcrumb-item,.statusbar-item,.tab,.command-center-quick-pick',
    '.view-lines,.margin-view-overlays,.xterm-screen,.monaco-icon-label,.monaco-count-badge',
    '.composite.title,.tabs-container,.statusbar,.terminal-tabs-list,.split-view-view .title-actions',
  ].join(',');
  const box = (e) => {
    const b = e.getBoundingClientRect();
    const x = Math.max(0, Math.ceil(b.x)),
      y = Math.max(0, Math.ceil(b.y));
    return [
      x,
      y,
      Math.min(innerWidth, Math.ceil(b.right)) - x,
      Math.min(innerHeight, Math.ceil(b.bottom)) - y,
    ];
  };
  const visible = (e) => {
    const [, , w, h] = box(e);
    return w > 1 && h > 1 && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
  };
  const text = (e) => (e?.innerText || '').trim().replace(/\s+/g, ' ').slice(0, 95);
  const label = (e) =>
    (e.getAttribute('aria-label') || e.title || e.getAttribute('placeholder') || text(e))
      .trim()
      .slice(0, 100);
  const cls = (e) =>
    e?.className
      ?.toString()
      .split(/\s+/)
      .filter((s) => s && !/^(hover|focused|active|checked|selected)$/.test(s))
      .join('.') ||
    e?.tagName ||
    '';
  function deep(selector) {
    const found = [];
    function visit(root) {
      found.push(...root.querySelectorAll(selector));
      for (const host of root.querySelectorAll('.shadow-root-host'))
        if (host.shadowRoot) visit(host.shadowRoot);
    }
    visit(document);
    return found.filter(visible);
  }
  function at(x, y) {
    let e = document.elementFromPoint(x, y);
    while (e?.shadowRoot) {
      const child = e.shadowRoot.elementFromPoint(x, y);
      if (!child || child === e) break;
      e = child;
    }
    return e;
  }
  const zone = (e) => e.closest('.part')?.classList[1] || 'overlay';
  function extra(scene) {
    if (scene === 'stateSash' || scene === 'stateLayout') {
      const side = deep('.part.sidebar')[0];
      return {
        sidebarWidth: side ? box(side)[2] : null,
        groups: deep('.part.editor .editor-group-container').length,
      };
    }
    if (scene === 'stateScroll') {
      const gutter = document.querySelector('.part.editor .monaco-editor .margin');
      const line = gutter?.querySelector('.line-numbers');
      if (!line) throw new Error('Missing editor line numbers');
      const offset =
        gutter.closest('.monaco-editor').getBoundingClientRect().top - line.getBoundingClientRect().top;
      return { scrollY: Math.round(offset + (Number(text(line)) - 1) * line.getBoundingClientRect().height) };
    }
    if (scene === 'stateModifiers' || scene === 'stateDrag')
      return { selectedText: deep('.part.editor .selected-text').length > 0 };
    if (scene === 'stateFiles')
      return {
        hasAdded: deep('.part.sidebar .monaco-list-row').some((e) => text(e).includes('audit-added.txt')),
      };
    if (scene?.startsWith('stateBlur')) return { focused: document.hasFocus() };
    return {};
  }
  function state([x, y], scene) {
    const e = at(x, y);
    const menus = deep('.monaco-menu').map((m) => ({
      rect: box(m),
      items: [...m.querySelectorAll('.action-item')]
        .filter(visible)
        .map((a) => ({
          name: text(a.querySelector('.action-label')) || text(a),
          disabled: !!a.querySelector('[aria-disabled=true]') || a.classList.contains('disabled'),
          checked: a.querySelector('[aria-checked]')?.getAttribute('aria-checked'),
        }))
        .filter((i) => i.name),
    }));
    const tip =
      deep('.monaco-hover,.workbench-hover')
        .map((t) => text(t))
        .filter(Boolean)[0] || '';
    return {
      ...extra(scene),
      hit: cls(e),
      label: e ? label(e) : '',
      cursor: e ? getComputedStyle(e).cursor : '',
      focus: cls(document.activeElement),
      menus,
      tip,
      selected: e
        ?.closest('[aria-expanded],[aria-checked],[aria-pressed]')
        ?.getAttributeNames()
        .filter((a) => ['aria-expanded', 'aria-checked', 'aria-pressed'].includes(a))
        .map((a) => a + '=' + e.closest('[' + a + ']').getAttribute(a))
        .join(','),
      side: deep('.part.sidebar').length ? text(document.querySelector('.part.sidebar .title-label')) : '',
      notifications: !!deep('.notifications-center').length,
      quick: !!deep('.quick-input-widget').length,
      panel: deep('.part.panel')[0] ? box(deep('.part.panel')[0]) : null,
      tab: text(deep('.part.panel .action-item.checked')[0]),
      tabs: deep('.tabs-container .tab').map(text),
      terminals: deep('.terminal-wrapper').length,
      auxiliary: deep('.part.auxiliarybar').length > 0,
      find: !!deep('.find-widget.visible').length,
      modal: deep('[role=dialog]').map((t) => text(t).slice(0, 25)),
    };
  }
  // Scan the entire centre cross, including the outside neighbours. Run lengths
  // use actual topmost DOM owners, not the CSS box or the icon's painted bounds.
  function inventory(scope) {
    const roots = deep(scope);
    const nodes = new Set();
    for (const root of roots) {
      if (root.matches(selectors)) nodes.add(root);
      for (const e of root.querySelectorAll('*')) {
        if (
          e.matches(selectors) ||
          (e.parentElement && getComputedStyle(e).cursor !== getComputedStyle(e.parentElement).cursor)
        )
          nodes.add(e);
      }
    }
    const targets = [],
      blocked = [];
    const ids = new Map();
    const id = (e) => {
      if (!ids.has(e)) ids.set(e, ids.size);
      return ids.get(e);
    };
    for (const e of nodes) {
      if (!visible(e)) continue;
      const rect = box(e),
        [x, y, w, h] = rect;
      const cx = x + Math.floor(w / 2),
        cy = y + Math.floor(h / 2);
      const info = {
        zone: zone(e),
        name: label(e),
        kind: cls(e),
        role: e.getAttribute('role'),
        rect,
        disabled: e.matches('[disabled],[aria-disabled=true],.disabled'),
        owner: id(e),
      };
      if (e.matches('.monaco-icon-label.file-icon'))
        info.iconWidth = parseFloat(getComputedStyle(e, '::before').width) || 0;
      const runs = [];
      let point = null,
        distance = Infinity;
      for (const axis of ['x', 'y']) {
        const [a, b] = axis === 'x' ? [x, x + w] : [y, y + h];
        let last;
        for (let i = a - 1; i <= b; i++) {
          const xp = axis === 'x' ? i : cx,
            yp = axis === 'y' ? i : cy;
          const leaf = at(xp, yp);
          if (!leaf) continue;
          const inside = e.contains(leaf);
          if (inside) {
            const d = Math.abs(xp - cx) + Math.abs(yp - cy);
            if (d < distance) {
              point = [xp, yp];
              distance = d;
            }
          }
          if (last?.id === id(leaf)) last.end = i;
          else {
            last = { axis, from: i, end: i, id: id(leaf), inside, hit: cls(leaf) };
            runs.push(last);
          }
        }
      }
      if (!point) blocked.push(info);
      else targets.push({ ...info, point, runs });
    }
    return { targets, blocked, roots: roots.length };
  }
  return { inventory, state };
}
