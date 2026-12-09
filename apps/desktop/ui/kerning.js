// Kerning pairs: a read-only table of the generated pairs (from the preview) and an editor for the
// manual pairs written to Config.kerning. Manual pairs win over generated ones (core decides).
import { state, on } from './state.js';
import { h } from './ui.js';
import { filterSortPairs, upsertPair } from './spacinglayout.js';

const MAX_ROWS = 200;
const ui = { query: '', key: 'left', dir: 1 };
const COLS = [
  { key: 'left', label: 'Left' },
  { key: 'right', label: 'Right' },
  { key: 'value', label: 'Adjustment', num: true },
];

/** How a glyph name is shown: the character when it has exactly one codepoint, else the name. */
function labelOf(name) {
  const g = state.preview?.glyphs.find((x) => x.name === name);
  const cp = g?.codepoints?.length === 1 ? g.codepoints[0] : null;
  return cp != null && cp > 0x20 ? String.fromCodePoint(cp) : name;
}

function generatedTable() {
  const caption = h('caption', { class: 'kt-caption' });
  const count = h('p', { class: 'kt-count', role: 'status' });
  const tbody = h('tbody');
  const note = h('p', { class: 'help' });
  const heads = COLS.map((c) => {
    const btn = h('button', { type: 'button', class: 'kt-sort', onclick: () => {
      if (ui.key === c.key) ui.dir = -ui.dir; else { ui.key = c.key; ui.dir = 1; }
      draw();
    } });
    return { c, btn, th: h('th', { scope: 'col', class: c.num ? 'num' : '' }, btn) };
  });
  const search = h('input', { type: 'search', id: 'kt-search', value: ui.query, placeholder: 'Search pairs, e.g. A or -60', autocomplete: 'off', spellcheck: false, 'aria-controls': 'kt-table',
    oninput: (e) => { ui.query = e.target.value; draw(); } });
  const table = h('table', { class: 'kt', id: 'kt-table' }, caption, h('thead', {}, h('tr', {}, heads.map((x) => x.th))), tbody);
  const wrap = h('div', { class: 'kt-wrap', role: 'region', tabIndex: 0, 'aria-label': 'Kerning pairs, scrolls vertically' }, table);

  function draw() {
    const pv = state.preview;
    const pairs = pv?.kerning ?? [];
    const total = pv?.kerning_count ?? pairs.length;
    const rows = filterSortPairs(pairs, ui);
    for (const { c, btn, th } of heads) {
      const on = ui.key === c.key;
      th.setAttribute('aria-sort', on ? (ui.dir > 0 ? 'ascending' : 'descending') : 'none');
      btn.textContent = `${c.label}${on ? (ui.dir > 0 ? ' ▲' : ' ▼') : ''}`;
      btn.setAttribute('aria-label', `Sort by ${c.label.toLowerCase()}`);
    }
    caption.textContent = 'Kerning pairs generated from the current spacing settings';
    count.textContent = `${total} ${total === 1 ? 'pair' : 'pairs'}${rows.length !== pairs.length ? `, ${rows.length} match` : ''}`;
    note.textContent = total > pairs.length ? `Only the first ${pairs.length} of ${total} pairs are listed here; all are written to the font.` : '';
    note.hidden = !note.textContent;
    tbody.replaceChildren(...rows.slice(0, MAX_ROWS).map((p) => h('tr', {},
      h('th', { scope: 'row', class: 'kt-glyph', title: p.left }, labelOf(p.left)),
      h('td', { class: 'kt-glyph', title: p.right, text: labelOf(p.right) }),
      h('td', { class: 'num', text: String(p.value) }))));
    if (!rows.length) tbody.append(h('tr', {}, h('td', { colspan: 3, class: 'empty-note', text: pv ? 'No pairs match.' : 'Pairs appear once the preview has loaded.' })));
    if (rows.length > MAX_ROWS) tbody.append(h('tr', {}, h('td', { colspan: 3, class: 'empty-note', text: `Showing the first ${MAX_ROWS} of ${rows.length}. Search to narrow the list.` })));
  }
  draw();
  const off = on('preview', () => { if (!wrap.isConnected) { off(); return; } draw(); });
  return h('div', { class: 'kt-box' }, h('div', { class: 'kt-bar' }, h('label', { for: 'kt-search', text: 'Search' }), search, count), note, wrap);
}

const I16 = 32767;
function manualEditor(ctx) {
  state.cfg.kerning ??= [];
  const list = h('ul', { class: 'km-list', 'aria-label': 'Manual kerning pairs' });
  const err = h('p', { class: 'help err', role: 'alert', id: 'km-err' });
  const left = h('input', { id: 'km-left', type: 'text', maxLength: 32, autocomplete: 'off', spellcheck: false, placeholder: 'A', 'aria-describedby': 'km-h km-err' });
  const right = h('input', { id: 'km-right', type: 'text', maxLength: 32, autocomplete: 'off', spellcheck: false, placeholder: 'V', 'aria-describedby': 'km-h km-err' });
  const value = h('input', { id: 'km-value', type: 'number', inputMode: 'numeric', step: 1, min: -I16, max: I16, placeholder: '-60', 'aria-describedby': 'km-h km-err' });
  const commit = (next) => { state.cfg.kerning = next; ctx.edited('config', 'kerning'); drawList(); };

  function drawList() {
    const items = state.cfg.kerning;
    list.replaceChildren(...items.map((p, i) => h('li', { class: 'km-row' },
      h('span', { class: 'km-pair' }, h('code', { text: p.left }), ' + ', h('code', { text: p.right })),
      h('span', { class: 'km-val', text: `${p.value} units` }),
      h('button', { type: 'button', class: 'btn btn-quiet btn-sm', 'aria-label': `Remove pair ${p.left} and ${p.right}`, text: 'Remove',
        onclick: () => { commit(items.filter((_, j) => j !== i)); (list.querySelector('button') ?? left).focus(); } }))));
    if (!items.length) list.append(h('li', { class: 'empty-note', text: 'No manual pairs yet.' }));
  }
  function add(e) {
    e?.preventDefault();
    const l = left.value.trim(), r = right.value.trim(), raw = value.value.trim();
    const v = Number(raw);
    const msg = !l || !r ? 'Enter both a left and a right glyph.'
      : raw === '' || !Number.isInteger(v) || v < -I16 || v > I16 ? `Enter a whole number from -${I16} to ${I16}.` : '';
    err.textContent = msg;
    left.toggleAttribute('aria-invalid', !l); right.toggleAttribute('aria-invalid', !r); value.toggleAttribute('aria-invalid', !!msg && !!l && !!r);
    if (msg) { (!l ? left : !r ? right : value).focus(); return; }
    commit(upsertPair(state.cfg.kerning, { left: l, right: r, value: v }));
    left.value = right.value = value.value = '';
    left.focus();
  }
  drawList();
  return h('form', { class: 'km', onsubmit: add, novalidate: true },
    h('div', { class: 'km-fields' },
      h('div', { class: 'ov-field' }, h('label', { for: 'km-left', text: 'Left' }), left),
      h('div', { class: 'ov-field' }, h('label', { for: 'km-right', text: 'Right' }), right),
      h('div', { class: 'ov-field' }, h('label', { for: 'km-value' }, 'Adjustment', h('span', { class: 'unit', text: ' units' })), value),
      h('button', { type: 'submit', class: 'btn btn-primary', text: 'Add pair' })),
    h('p', { class: 'help', id: 'km-h', text: 'Left and right accept a character (A), a code point (U+0056) or a glyph name. Negative values pull the pair closer. A manual pair replaces the generated one.' }),
    err, list);
}

export function spacingPanel(ctx) {
  return h('div', { class: 'sp-panel' },
    h('fieldset', { class: 'group' }, h('legend', { text: 'Manual kerning pairs' }), h('div', { class: 'kt-pad' }, manualEditor(ctx))),
    h('fieldset', { class: 'group' }, h('legend', { text: 'Generated kerning pairs' }), h('div', { class: 'kt-pad' }, generatedTable())));
}
