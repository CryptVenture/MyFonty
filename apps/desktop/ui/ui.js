// DOM helpers shared by every view. No innerHTML with untrusted data anywhere.

/** h('div', { class: 'x', onclick, aria: { label }, data: { k }, text }, ...children) */
export function h(tag, attrs = {}, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs ?? {})) {
    if (v == null || v === false) continue;
    if (k === 'class') el.className = v;
    else if (k === 'text') el.textContent = v;
    else if (k === 'aria') for (const [a, av] of Object.entries(v)) el.setAttribute(`aria-${a}`, av);
    else if (k === 'data') for (const [d, dv] of Object.entries(v)) el.dataset[d] = dv;
    else if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
    else if (k in el && k !== 'list') el[k] = v;
    else el.setAttribute(k, v === true ? '' : v);
  }
  append(el, children);
  return el;
}
export function append(el, children) {
  for (const c of children.flat(Infinity)) {
    if (c == null || c === false) continue;
    el.append(c.nodeType ? c : document.createTextNode(String(c)));
  }
  return el;
}
export const clear = (el) => { el.replaceChildren(); return el; };
export const $ = (sel, root = document) => root.querySelector(sel);
export const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];

export function debounce(fn, ms) {
  let t;
  const d = (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); };
  d.flush = (...a) => { clearTimeout(t); fn(...a); };
  d.cancel = () => clearTimeout(t);
  return d;
}

// ---- formatting ----------------------------------------------------------------------------

export function fmtBytes(n) {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 / 1024).toFixed(2)} MB`;
}
export const cpLabel = (cp) => `U+${cp.toString(16).toUpperCase().padStart(4, '0')}`;
/** Printable stand-in for a codepoint (control/space/combining characters get a visible symbol). */
export function cpChar(cp) {
  if (cp === 0x20) return '␠';
  if (cp === 0xa0) return '␣';
  if (cp < 0x20 || (cp >= 0x7f && cp < 0xa0)) return '␀';
  if (/\p{M}/u.test(String.fromCodePoint(cp))) return '◌' + String.fromCodePoint(cp);
  return String.fromCodePoint(cp);
}
export const basename = (p) => (p ?? '').split(/[\\/]/).pop();
/** File stem as used for `cfg.glyphs` keys (name without the last extension). */
export function stemOf(p) {
  const b = basename(p);
  const i = b.lastIndexOf('.');
  return (i > 0 ? b.slice(0, i) : b).normalize('NFC');
}
export const joinPath = (dir, name) => dir + (dir.includes('\\') && !dir.includes('/') ? '\\' : '/') + name;
export const platformFileManager = () =>
  /Mac/i.test(navigator.platform) ? 'Finder' : /Win/i.test(navigator.platform) ? 'File Explorer' : 'file manager';

// ---- SVG (strings; path data is sanitised to the path grammar before use) ---------------------

export const safePath = (d) => String(d ?? '').replace(/[^MmLlHhVvCcSsQqTtAaZz0-9eE.,+\-\s]/g, '');
export const svgEl = (html) => {
  const t = document.createElement('template');
  t.innerHTML = html.trim();
  return t.content.firstElementChild;
};

// ---- toast -----------------------------------------------------------------------------------

export function toast(message, kind = 'info', ms = 4200) {
  const host = $('#toasts');
  const el = h('div', { class: `toast toast-${kind}`, role: kind === 'error' ? 'alert' : 'status' }, message);
  host.append(el);
  setTimeout(() => { el.classList.add('out'); setTimeout(() => el.remove(), 250); }, ms);
}

// ---- modal -----------------------------------------------------------------------------------

/** Resolves with the `value` of the clicked button (or `null` on Escape). */
export function modal({ title, body, buttons }) {
  return new Promise((resolve) => {
    const dlg = h('dialog', { class: 'modal', aria: { labelledby: 'modal-title' } });
    const done = (v) => { dlg.close(); dlg.remove(); resolve(v); };
    dlg.append(
      h('h2', { id: 'modal-title', text: title }),
      h('div', { class: 'modal-body' }, body),
      h('div', { class: 'modal-actions' },
        buttons.map((b) => h('button', { class: `btn ${b.primary ? 'btn-primary' : ''} ${b.danger ? 'btn-danger' : ''}`, type: 'button', onclick: () => done(b.value), autofocus: !!b.primary, text: b.label }))),
    );
    dlg.addEventListener('cancel', (e) => { e.preventDefault(); done(null); });
    document.body.append(dlg);
    dlg.showModal();
  });
}

// ---- tiny shared widgets ---------------------------------------------------------------------

export const SEVERITIES = ['error', 'warning', 'info'];
export const severityLabel = { error: 'Error', warning: 'Warning', info: 'Info' };

export function chip(text, kind = '') {
  return h('span', { class: `chip ${kind ? 'chip-' + kind : ''}`, text });
}

/** Segmented toggle buttons (aria-pressed). Returns the container. */
export function toggles(items, current, onPick, label) {
  const wrap = h('div', { class: 'seg', role: 'group', aria: { label } });
  items.forEach((it, i) => {
    wrap.append(h('button', {
      type: 'button', class: 'seg-btn', aria: { pressed: String(it.value === current) },
      onclick: () => {
        onPick(it.value);
        [...wrap.children].forEach((b, j) => b.setAttribute('aria-pressed', String(i === j)));
      },
    }, it.label, it.count != null ? h('span', { class: 'seg-count', text: it.count }) : null));
  });
  return wrap;
}

export const ICONS = {
  glyphs: '<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M4 16V5l6 8 6-8v11" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/></svg>',
  settings: '<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M3 6h9M16 6h1M3 14h1M8 14h9" stroke="currentColor" stroke-width="2" stroke-linecap="round" fill="none"/><circle cx="14" cy="6" r="2" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="6" cy="14" r="2" fill="none" stroke="currentColor" stroke-width="2"/></svg>',
  build: '<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M6 3.5v13l10-6.5z" fill="currentColor"/></svg>',
  test: '<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M2.5 16 7 4l4.5 12M4 12h6M13 16l2.5-6.5L18 16M13.9 14h3.2" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>',
  folder: '<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M2.5 5.5a1 1 0 0 1 1-1h4l1.7 2h7.3a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-13a1 1 0 0 1-1-1z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></svg>',
  file: '<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M5 2.5h6l4 4v11H5z M11 2.5v4h4" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></svg>',
  search: '<svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="8.5" cy="8.5" r="5" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="m12.5 12.5 4 4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>',
};
export const icon = (name) => svgEl(ICONS[name]);

export const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
