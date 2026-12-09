// Glyphs view: filterable grid, detail pane with guides + per-glyph overrides, diagnostics panel.
import { state, on, emit } from './state.js';
import { h, $, $$, clear, icon, esc, cpLabel, cpChar, stemOf, basename, debounce, chip, toggles, severityLabel, SEVERITIES, svgEl } from './ui.js';
import { spacingStrip } from './spacing.js';
import { glyphSvg, metricsOf, GUIDES } from './glyphart.js';
import { GLYPH_FIELDS, ALIGN_CLASSES } from './schema.js';
import { allDiagnostics, countBySeverity, targetKey, diagList } from './diagnostics.js';
import { reveal } from './api.js';
import { italicOn, italicOrigin } from './italics.js';
import { hasMasters, weightStops, weightRange, tickPercent, describeWeight, coverageMap, coverageOf, drawnMasters, COVERAGE } from './weights.js';

let ctx; // { edited(kind), refreshNow(), openSettings(sectionId) }
let root;
let items = [];
const el = {};

export const keyOf = (g) => (g.source ? stemOf(g.source) : `gen:${g.name}`);

export function glyphItems() {
  const pv = state.preview;
  if (!pv) return [];
  const ov = state.cfg?.glyphs ?? {};
  const out = pv.glyphs.map((g) => {
    const stem = g.source ? stemOf(g.source) : null;
    return { key: keyOf(g), g, stem, generated: g.generated, unencoded: !g.generated && g.codepoints.length === 0, ignored: !!(stem && ov[stem]?.ignore) };
  });
  const have = new Set(out.map((i) => i.stem).filter(Boolean));
  for (const [stem, o] of Object.entries(ov)) {
    if (o.ignore && !have.has(stem)) {
      out.push({ key: stem, stem, stub: true, ignored: true, generated: false, unencoded: false,
        g: { name: stem, codepoints: [], advance: Math.round(pv.units_per_em * 0.6), path_d: '', generated: false, source: null } });
    }
  }
  return out;
}

function severityMap() {
  const m = new Map();
  for (const d of allDiagnostics()) {
    const k = targetKey(d, items);
    if (!k) continue;
    const cur = m.get(k);
    if (!cur || SEVERITIES.indexOf(d.severity) < SEVERITIES.indexOf(cur)) m.set(k, d.severity);
  }
  return m;
}

// ---- layout ---------------------------------------------------------------------------------

export function mountGlyphs(container, context) {
  ctx = context;
  root = container;
  el.search = h('input', { type: 'search', id: 'glyph-search', placeholder: 'Search by character, U+code, name or file', autocomplete: 'off', spellcheck: false,
    oninput: (e) => { state.filter.query = e.target.value; renderGrid(); } });
  el.kinds = h('div', { class: 'kinds' });
  el.style = h('div', { class: 'style-switch', hidden: true });
  el.zoom = h('input', { type: 'range', id: 'glyph-zoom', min: 96, max: 240, step: 8, value: 140, 'aria-label': 'Tile size',
    oninput: (e) => el.grid.style.setProperty('--cell', `${e.target.value}px`) });
  el.busy = h('span', { class: 'busy', role: 'status', 'aria-live': 'polite' });
  el.banner = h('div', { class: 'banner-slot' });
  el.weightBar = h('div', { class: 'weight-bar', hidden: true });
  el.grid = h('div', { class: 'grid', role: 'listbox', 'aria-label': 'Glyphs', 'aria-orientation': 'horizontal', onclick: onGridClick, onkeydown: onGridKey });
  el.gridWrap = h('div', { class: 'grid-wrap' }, el.banner, el.grid);
  el.detail = h('aside', { class: 'detail', 'aria-label': 'Glyph details' });
  el.diag = h('section', { class: 'diag-panel', 'aria-label': 'Diagnostics' });

  const toolbar = h('div', { class: 'toolbar' },
    h('label', { class: 'search', for: 'glyph-search' }, icon('search'), h('span', { class: 'sr-only', text: 'Search glyphs' }), el.search),
    el.kinds,
    el.style,
    h('span', { class: 'toolbar-spacer' }),
    el.busy,
    h('label', { class: 'zoom' }, h('span', { class: 'sr-only', text: 'Tile size' }), h('span', { class: 'zoom-small', 'aria-hidden': 'true', text: 'A' }), el.zoom, h('span', { class: 'zoom-big', 'aria-hidden': 'true', text: 'A' })),
    h('button', { type: 'button', class: 'btn btn-quiet', onclick: () => ctx.refreshNow(), title: 'Re-read the folder', text: 'Refresh' }),
  );
  root.replaceChildren(h('div', { class: 'glyphs-layout' },
    h('div', { class: 'glyphs-main' }, toolbar, el.weightBar, el.gridWrap, el.diag),
    el.detail));
  el.grid.style.setProperty('--cell', '140px');

  on('preview', onPreview);
  on('preview-busy', renderBusy);
  on('cfg-changed', renderWeightBar);
  on('weight', syncWeightBar);
  on('italic-preview', renderStyleSwitch);
  on('cfg-changed', renderStyleSwitch);
  on('selection', () => { markSelected(); renderDetail(true); });
  on('diag-toggle', renderDiagPanel);
  on('project', () => { items = []; state.filter = { query: '', kind: 'all' }; el.search.value = ''; weightSig = ''; delete el.style.dataset.cur; renderStyleSwitch(); renderWeightBar(); });
  renderDiagPanel();
  renderDetail(true);
}

// ---- weight scrubber ----------------------------------------------------------------------------

let weightSig = '';
const weightNow = () => state.weight ?? state.cfg?.style.weight;

/** Slider over the weight axis with the master names as ticks. Rebuilt only when the weights change,
 *  so dragging is never interrupted by the preview coming back. */
function renderWeightBar() {
  const cfg = state.cfg;
  if (!cfg || !hasMasters(cfg)) { el.weightBar.hidden = true; weightSig = ''; el.weightBar.replaceChildren(); return; }
  const range = weightRange(cfg, state.preview);
  const stops = weightStops(cfg);
  const sig = JSON.stringify([range, stops]);
  el.weightBar.hidden = false;
  if (sig === weightSig && el.weightBar.firstChild) { syncWeightBar(); return; }
  weightSig = sig;
  el.wRange = h('input', { type: 'range', id: 'weight-scrub', min: range[0], max: range[1], step: 1, value: weightNow(),
    'aria-describedby': 'weight-caption',
    oninput: (e) => { const v = Number(e.target.value); ctx.setWeight(v === cfg.style.weight ? null : v); } });
  el.wCaption = h('p', { class: 'weight-caption', id: 'weight-caption', role: 'status' });
  el.wReset = h('button', { type: 'button', class: 'btn btn-quiet btn-sm', text: 'Back to base', onclick: () => { ctx.setWeight(null); } });
  const ticks = h('div', { class: 'weight-ticks' }, stops.map((t) => {
    const b = h('button', { type: 'button', class: `tick tick-${t.kind}`, title: `${t.name} ${t.weight}${t.kind === 'synthetic' ? ' (synthesized)' : ''}`,
      onclick: () => ctx.setWeight(t.weight === cfg.style.weight ? null : t.weight) },
    h('span', { class: 'tick-name', text: t.name }), h('span', { class: 'tick-w', text: t.weight }));
    b.style.setProperty('--pos', `${tickPercent(t.weight, range)}%`);
    return b;
  }));
  el.weightBar.replaceChildren(
    h('div', { class: 'weight-row' }, h('label', { for: 'weight-scrub', text: 'Weight' }), h('div', { class: 'weight-track' }, el.wRange, ticks), el.wReset),
    el.wCaption);
  syncWeightBar();
}

function syncWeightBar() {
  if (!el.wRange || !state.cfg || !hasMasters(state.cfg)) return;
  const w = weightNow();
  if (document.activeElement !== el.wRange) el.wRange.value = String(w);
  const base = w === state.cfg.style.weight;
  el.wCaption.textContent = `${describeWeight(state.cfg, w)}${base ? '' : '. Preview only: your adjustments and spacing apply to every weight.'}`;
  el.wReset.hidden = base;
}

/** Upright | Italic, only for a project that makes an italic companion. What it shows is what a build writes. */
function renderStyleSwitch() {
  const cfg = state.cfg;
  const on_ = cfg && italicOn(cfg);
  el.style.hidden = !on_;
  if (!on_) { el.style.replaceChildren(); return; }
  const cur = state.previewItalic ? 'italic' : 'upright';
  if (el.style.dataset.cur === cur && el.style.firstChild) return;
  el.style.dataset.cur = cur;
  el.style.replaceChildren(toggles([{ value: 'upright', label: 'Upright' }, { value: 'italic', label: 'Italic' }], cur, (v) => ctx.setItalicPreview(v === 'italic'), 'Style shown'));
}

function onPreview() {
  renderStyleSwitch();
  renderWeightBar();
  items = glyphItems();
  renderKinds();
  renderBanner();
  renderGrid();
  renderDetail(false);
  renderDiagPanel();
  renderBusy();
}

function renderBusy() {
  el.busy.textContent = state.previewBusy ? 'Updating…' : '';
}

function renderBanner() {
  const e = state.previewError;
  const pv = state.preview;
  clear(el.banner);
  if (e) {
    const soon = e.kind === 'not-implemented';
    el.banner.append(h('div', { class: `banner banner-${soon ? 'info' : 'error'}`, role: 'alert' },
      h('strong', { text: soon ? 'The glyph engine is not available in this build yet.' : 'Could not read the glyphs.' }),
      h('span', { text: e.kind === 'diagnostics' ? ' Fix the errors listed under Diagnostics, then refresh.' : ` ${e.message}` }),
      h('button', { class: 'btn btn-sm', type: 'button', onclick: () => ctx.refreshNow(), text: 'Try again' })));
  } else if (pv && !pv.glyphs.some((g) => !g.generated) && !items.some((i) => i.stub)) {
    el.banner.append(h('div', { class: 'banner banner-info' },
      h('strong', { text: 'No SVG files found.' }),
      h('span', { text: ` Add .svg files to ${state.cfg.input.dir}, or turn on subfolders in Source files.` }),
      h('button', { class: 'btn btn-sm', type: 'button', onclick: () => ctx.openSettings('input'), text: 'Source settings' })));
  }
}

// ---- toolbar chips ----------------------------------------------------------------------------

const KINDS = [
  { value: 'all', label: 'All', test: () => true },
  { value: 'issues', label: 'Issues', test: (i, sev) => sev.has(i.key) },
  { value: 'imported', label: 'Imported', test: (i) => !i.generated && !i.ignored },
  { value: 'generated', label: 'Generated', test: (i) => i.generated },
  { value: 'unencoded', label: 'Unencoded', test: (i) => i.unencoded },
  { value: 'ignored', label: 'Left out', test: (i) => i.ignored },
];

function renderKinds() {
  const sev = severityMap();
  clear(el.kinds);
  el.kinds.append(toggles(
    KINDS.map((k) => ({ value: k.value, label: k.label, count: items.filter((i) => k.test(i, sev)).length })),
    state.filter.kind, (v) => { state.filter.kind = v; renderGrid(); }, 'Show'));
}

function visibleItems() {
  const sev = severityMap();
  const kind = KINDS.find((k) => k.value === state.filter.kind) ?? KINDS[0];
  const q = state.filter.query.trim().toLowerCase();
  return items.filter((i) => {
    if (!kind.test(i, sev)) return false;
    if (!q) return true;
    const hay = [i.g.name, i.stem ?? '', basename(i.g.source ?? ''), ...i.g.codepoints.flatMap((c) => [cpLabel(c).toLowerCase(), String.fromCodePoint(c)])].join('\n').toLowerCase();
    return hay.includes(q);
  });
}

// ---- grid -------------------------------------------------------------------------------------

function captionOf(i) {
  const cps = i.g.codepoints;
  if (i.stub) return 'left out';
  if (!cps.length) return i.generated ? i.g.name : 'unencoded';
  return cps.length > 1 ? `${cpLabel(cps[0])} +${cps.length - 1}` : cpLabel(cps[0]);
}

function renderGrid() {
  const pv = state.preview;
  const vis = pv ? visibleItems() : [];
  const sev = severityMap();
  const sel = state.selected;
  const focusKey = sel && vis.some((i) => i.key === sel) ? sel : vis[0]?.key;
  el.grid.innerHTML = vis.map((i) => {
    const s = sev.get(i.key);
    const origin = i.generated || i.stub ? null : italicOrigin(pv, i.g.name);
    const badges = [
      i.generated ? '<span class="badge badge-gen">generated</span>' : '',
      origin === 'drawn' ? '<span class="badge badge-drawn" title="You drew this italic glyph">drawn</span>' : '',
      origin === 'synthesized' ? '<span class="badge badge-synth" title="Slanted from the upright glyph">slanted</span>' : '',
      i.ignored ? '<span class="badge badge-off">left out</span>' : '',
      s ? `<span class="dot dot-${s}" title="${esc(severityLabel[s])}"><span class="sr-only">${esc(severityLabel[s])} on this glyph</span></span>` : '',
    ].join('');
    const art = i.stub ? '<span class="art art-stub"></span>' : glyphSvg(pv, i.g);
    const cps = i.g.codepoints;
    return `<button type="button" class="cell${i.ignored ? ' is-off' : ''}" role="option" data-key="${esc(i.key)}" aria-selected="${i.key === sel}" tabindex="${i.key === focusKey ? 0 : -1}" aria-label="${esc(`${cps.length ? cpLabel(cps[0]) + ' ' : ''}${i.g.name}`)}">`
      + `<span class="cell-art">${art}</span><span class="cell-badges">${badges}</span>`
      + `<span class="cell-meta"><span class="cell-cp">${esc(captionOf(i))}</span><span class="cell-name">${esc(i.g.name)}</span></span></button>`;
  }).join('');
  if (pv && !vis.length) {
    el.grid.append(h('p', { class: 'empty-note grid-empty', text: items.length ? 'No glyphs match this filter.' : '' }));
  }
}

function markSelected() {
  for (const c of $$('.cell', el.grid)) c.setAttribute('aria-selected', String(c.dataset.key === state.selected));
}

function select(key, { focus = false } = {}) {
  state.selected = key;
  emit('selection');
  const cell = $$('.cell', el.grid).find((c) => c.dataset.key === key);
  for (const c of $$('.cell', el.grid)) c.tabIndex = c === cell ? 0 : -1;
  if (cell && focus) { cell.focus(); cell.scrollIntoView({ block: 'nearest' }); }
}
export const selectGlyph = (key) => { state.filter = { query: '', kind: 'all' }; if (el.search) el.search.value = ''; renderKinds(); renderGrid(); select(key, { focus: true }); };

function onGridClick(e) {
  const c = e.target.closest('.cell');
  if (c) select(c.dataset.key);
}

function onGridKey(e) {
  const cells = $$('.cell', el.grid);
  const i = cells.indexOf(document.activeElement);
  if (i < 0) return;
  const top = cells[0].offsetTop;
  const cols = Math.max(1, cells.filter((c) => c.offsetTop === top).length);
  const move = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: cols, ArrowUp: -cols, Home: -i, End: cells.length - 1 - i, PageDown: cols * 3, PageUp: -cols * 3 }[e.key];
  if (move != null) {
    e.preventDefault();
    const n = Math.min(cells.length - 1, Math.max(0, i + move));
    select(cells[n].dataset.key, { focus: true });
  } else if (e.key === 'Enter') {
    e.preventDefault();
    $('input, select', el.detail)?.focus();
  }
}

export function focusSearch() { el.search?.focus(); el.search?.select(); }

// ---- detail pane -------------------------------------------------------------------------------

const currentItem = () => items.find((i) => i.key === state.selected);
let detailKey = null;
const dyn = {};

function renderDetail(rebuild) {
  const it = currentItem();
  if (!it) {
    detailKey = null;
    el.detail.replaceChildren(h('div', { class: 'detail-empty' },
      h('h2', { text: 'No glyph selected' }),
      h('p', { text: 'Pick a glyph to see it against the baseline, x-height and cap-height, and to adjust how it is placed.' }),
      h('p', { class: 'hint', text: 'Arrow keys move between glyphs. Press / to search.' })));
    return;
  }
  if (rebuild || detailKey !== it.key || !dyn.art) {
    detailKey = it.key;
    buildDetail(it);
  }
  updateDetail(it);
}

function buildDetail(it) {
  dyn.title = h('h2', { class: 'detail-title' });
  dyn.sub = h('p', { class: 'detail-sub' });
  dyn.art = h('div', { class: 'detail-art' });
  dyn.legend = h('dl', { class: 'legend' });
  dyn.facts = h('dl', { class: 'facts' });
  dyn.issues = h('div', { class: 'detail-issues' });
  dyn.strip = h('div', { class: 'detail-strip' });
  el.detail.replaceChildren(dyn.title, dyn.sub, dyn.art, dyn.legend, dyn.issues, dyn.facts, dyn.strip, buildOverrides(it));
}

function updateDetail(it) {
  const pv = state.preview;
  const g = it.g;
  const cp = g.codepoints[0];
  dyn.title.replaceChildren(h('span', { class: 'detail-char', 'aria-hidden': 'true', text: cp != null ? cpChar(cp) : '' }));
  if (g.name !== (cp != null ? String.fromCodePoint(cp) : null)) dyn.title.append(h('span', { text: g.name }));
  dyn.sub.textContent = [cp != null ? cpLabel(cp) : (it.generated ? 'Generated by MyFonty' : 'No Unicode mapping'), it.ignored ? 'left out of the font' : ''].filter(Boolean).join(' · ');
  dyn.art.replaceChildren(it.stub ? h('div', { class: 'art-stubbox', text: 'This file is left out of the font.' }) : svgEl(glyphSvg(pv, g, { detail: true })));

  const m = metricsOf(pv);
  clear(dyn.legend);
  for (const gd of GUIDES) {
    if (!gd.value(m) && gd.id !== 'base') continue;
    dyn.legend.append(h('div', { class: 'legend-row' }, h('dt', {}, h('span', { class: `swatch ${gd.cls}` }), gd.label), h('dd', { text: String(gd.value(m)) })));
  }

  const entry = state.scan?.entries.find((e) => stemOf(e.file) === it.stem);
  clear(dyn.facts);
  const fact = (k, v) => v != null && dyn.facts.append(h('div', { class: 'fact' }, h('dt', { text: k }), h('dd', {}, v)));
  fact('Advance', it.stub ? null : `${g.advance} units`);
  if (!it.stub && g.path_d && g.lsb != null) { fact('Left bearing', `${g.lsb} units`); fact('Right bearing', `${g.rsb} units`); }
  if (entry) fact('Mapping', mappingLabel(entry.mapping));
  const origin = it.stub || it.generated ? null : italicOrigin(pv, g.name);
  if (origin) fact('Italic', origin === 'drawn' ? 'Drawn by you (italic folder)' : `Slanted from the upright by ${pv.italic_info?.angle ?? ''}°`);
  const drawn = drawnMasters(state.scan?.masters);
  if (drawn.length && !it.stub) {
    const cov = coverageOf(coverageMap(allDiagnostics(), state.scan.masters), it.stem, g.name);
    fact('Weight folders', h('span', { class: 'cov-list' }, drawn.map((m) => covChip(m.name, cov.find(([n]) => n === m.name)?.[1]))));
  }
  fact('Source', g.source ? h('span', { class: 'src' }, h('span', { class: 'src-name', title: g.source, text: basename(g.source) }), h('button', { type: 'button', class: 'btn btn-quiet btn-sm', onclick: () => reveal(g.source).catch(() => {}), text: 'Show file' })) : (it.generated ? 'Generated' : null));

  dyn.strip.replaceChildren();
  if (!it.stub && cp != null && g.path_d) {
    const c = String.fromCodePoint(cp);
    dyn.strip.append(h('h3', { text: 'In context' }), spacingStrip({ id: 'sp-glyph', title: `${g.name} in context`, fixedText: `HH${c}HH nn${c}nn`, size: 40 }));
  }

  const mine = allDiagnostics().filter((d) => targetKey(d, items) === it.key);
  dyn.issues.replaceChildren(mine.length ? h('div', {}, h('h3', { text: 'Issues' }), diagList(mine)) : '');
}

export function mappingLabel(m) {
  const cps = m.codepoints;
  switch (m.kind) {
    case 'notdef': return '.notdef (missing glyph)';
    case 'codepoint': return `${cpLabel(cps[0])}  ${cpChar(cps[0])}`;
    case 'ligature': return `Ligature of ${cps.map((c) => cpChar(c)).join(' + ')}`;
    case 'alternate': return `Alternate .${m.tag} of ${m.base_kind === 'ligature' ? 'ligature' : cps.map(cpLabel).join(' + ')}`;
    default: return 'No Unicode mapping';
  }
}

// ---- per-glyph overrides -------------------------------------------------------------------------

function buildOverrides(it) {
  const wrap = h('section', { class: 'overrides', 'aria-labelledby': 'ov-h' }, h('h3', { id: 'ov-h', text: 'Adjust this glyph' }));
  if (!it.stem) {
    wrap.append(h('p', { class: 'hint', text: 'MyFonty generated this glyph, so there is no file to adjust.' }));
    return wrap;
  }
  const stem = it.stem;
  const list = h('datalist', { id: 'align-classes' }, ALIGN_CLASSES.map((c) => h('option', { value: c })));
  const ov = () => state.cfg.glyphs[stem] ?? {};
  const commit = (key, value) => {
    const o = { ...ov() };
    if (value == null || value === '' || value === false) delete o[key]; else o[key] = value;
    if (Object.keys(o).length) state.cfg.glyphs[stem] = o; else delete state.cfg.glyphs[stem];
    resetBtn.hidden = !state.cfg.glyphs[stem];
    ctx.edited('glyph');
  };
  const resetBtn = h('button', { type: 'button', class: 'btn btn-quiet btn-sm', hidden: !state.cfg.glyphs[stem], text: 'Reset adjustments', onclick: () => {
    delete state.cfg.glyphs[stem];
    buildDetail(currentItem()); updateDetail(currentItem());
    ctx.edited('glyph');
  } });
  const form = h('div', { class: 'ov-form' });
  for (const f of GLYPH_FIELDS) {
    const id = `ov-${f.key}`;
    const cur = ov()[f.key];
    let input;
    if (f.type === 'bool') {
      input = h('input', { type: 'checkbox', id, checked: !!cur, onchange: (e) => commit(f.key, e.target.checked) });
      form.append(h('div', { class: 'ov-field ov-bool' }, h('label', { class: 'check', for: id }, input, h('span', { text: f.label }))));
      continue;
    }
    const help = f.help ? h('p', { class: 'help', id: `${id}-h`, text: f.help }) : null;
    if (f.type === 'number') {
      const err = h('p', { class: 'help err', id: `${id}-e`, role: 'alert' });
      input = h('input', { type: 'number', id, inputMode: 'decimal', step: f.step ?? 1, min: f.min, max: f.max, value: cur ?? '', placeholder: 'Automatic', 'aria-describedby': help ? `${id}-h ${id}-e` : `${id}-e`,
        oninput: (e) => {
          const raw = e.target.value;
          if (raw === '') { err.textContent = ''; e.target.removeAttribute('aria-invalid'); commit(f.key, null); return; }
          let v = Number(raw);
          if (f.int) v = Math.round(v);
          const bad = !Number.isFinite(v) || (f.min != null && v < f.min) || (f.max != null && v > f.max);
          e.target.toggleAttribute('aria-invalid', bad);
          err.textContent = bad ? `Enter a number${f.min != null ? ` from ${f.min}` : ''}${f.max != null ? ` to ${f.max}` : ''}.` : '';
          if (!bad) commit(f.key, v);
        } });
      const auto = f.bearing ? h('button', { type: 'button', class: 'btn btn-quiet btn-sm', hidden: cur == null, text: 'Reset to automatic', 'aria-label': `Reset ${f.label.toLowerCase()} to automatic`,
        onclick: () => { input.value = ''; err.textContent = ''; input.removeAttribute('aria-invalid'); auto.hidden = true; commit(f.key, null); input.focus(); } }) : null;
      if (auto) input.addEventListener('input', () => { auto.hidden = input.value === ''; });
      form.append(h('div', { class: 'ov-field' }, h('label', { for: id }, f.label, f.unit ? h('span', { class: 'unit', text: ` ${f.unit}` }) : null), input, help, err, auto));
    } else {
      input = h('input', { type: 'text', id, value: cur ?? '', placeholder: f.placeholder, list: undefined, autocomplete: 'off', spellcheck: false, 'aria-describedby': help ? `${id}-h` : null,
        oninput: (e) => commit(f.key, e.target.value.trim()) });
      if (f.list) input.setAttribute('list', f.list);
      form.append(h('div', { class: 'ov-field' }, h('label', { for: id, text: f.label }), input, help));
    }
  }
  wrap.append(form, list, h('div', { class: 'ov-actions' }, resetBtn));
  return wrap;
}

// ---- diagnostics panel -------------------------------------------------------------------------------

const SEV_PLURAL = { error: 'Errors', warning: 'Warnings', info: 'Notes' };
const diagUi = { tab: 'diagnostics', sev: new Set(SEVERITIES), onlyUnmapped: true };

function renderDiagPanel() {
  const diags = allDiagnostics();
  const counts = countBySeverity(diags);
  const entries = state.scan?.entries ?? [];
  const unmapped = entries.filter((e) => e.mapping.kind === 'unmapped').length;
  el.diag.classList.toggle('closed', !state.diagOpen);

  const tab = (id, label, n, cls = '') => h('button', { type: 'button', role: 'tab', class: `tab ${cls}`, id: `dtab-${id}`, 'aria-selected': String(diagUi.tab === id), 'aria-controls': 'diag-body',
    onclick: () => { diagUi.tab = id; state.diagOpen = true; renderDiagPanel(); } }, label, h('span', { class: 'seg-count', text: n }));

  const head = h('div', { class: 'diag-head' },
    h('div', { class: 'tabs', role: 'tablist', 'aria-label': 'Diagnostics panel' }, tab('diagnostics', 'Diagnostics', diags.length), tab('files', 'Files and mapping', entries.length || (unmapped ? unmapped : 0))),
    diagUi.tab === 'diagnostics' ? h('div', { class: 'sev-filter', role: 'group', 'aria-label': 'Severity' }, SEVERITIES.map((s) => h('button', {
      type: 'button', class: `chip chip-${s} chip-btn`, 'aria-pressed': String(diagUi.sev.has(s)),
      onclick: () => { diagUi.sev.has(s) ? diagUi.sev.delete(s) : diagUi.sev.add(s); renderDiagPanel(); },
    }, `${SEV_PLURAL[s]} ${counts[s]}`))) : h('label', { class: 'check check-sm' },
      h('input', { type: 'checkbox', checked: diagUi.onlyUnmapped, onchange: (e) => { diagUi.onlyUnmapped = e.target.checked; renderDiagPanel(); } }), h('span', { text: drawnMasters(state.scan?.masters).length ? 'Only files with issues' : 'Only unmapped files' })),
    h('span', { class: 'toolbar-spacer' }),
    h('button', { type: 'button', class: 'btn btn-quiet btn-sm', 'aria-expanded': String(state.diagOpen), onclick: () => { state.diagOpen = !state.diagOpen; renderDiagPanel(); }, text: state.diagOpen ? 'Hide' : 'Show' }));

  const body = h('div', { class: 'diag-body', id: 'diag-body', role: 'tabpanel', 'aria-labelledby': `dtab-${diagUi.tab}` });
  if (state.diagOpen) {
    if (diagUi.tab === 'diagnostics') body.append(diagList(diags, { items, onJump: (k) => selectGlyph(k), filter: diagUi.sev }));
    else body.append(filesTable(entries));
  }
  el.diag.replaceChildren(head, body);
}

const COV_KIND = { missing: 'warning', flat: 'warning', repaired: 'info' };
const COV_BY_ID = Object.fromEntries(Object.values(COVERAGE).map((c) => [c.id, c]));

/** One master's state for one glyph: a chip when something is off, a quiet "ok" otherwise. */
function covChip(master, stateId) {
  if (!stateId) return h('span', { class: 'cov cov-ok', title: `${master}: drawn and used`, text: `${master}: ok` });
  const c = COV_BY_ID[stateId];
  return h('span', { class: `chip chip-${COV_KIND[stateId]} cov`, title: c.help, text: `${master}: ${c.label}` });
}

/** The weight folders as a small table: files found and glyphs missing per weight. */
function weightFolders(masters) {
  if (!masters.length) return null;
  return h('table', { class: 'files weight-folders', 'aria-label': 'Weight folders' },
    h('thead', {}, h('tr', {}, ['Weight', 'Source', 'Files', 'Missing glyphs'].map((t) => h('th', { scope: 'col', text: t })))),
    h('tbody', {}, masters.map((m) => h('tr', {},
      h('td', {}, `${m.name} ${m.weight}`, m.base ? chip('base', 'format') : null),
      h('td', { class: 'mono', title: m.dir ?? '', text: m.synthetic ? 'synthesized from the base' : basename(m.dir ?? '') }),
      h('td', { text: m.synthetic ? '–' : m.files }),
      h('td', {}, m.synthetic || m.base ? '–' : (m.missing.length ? chip(`${m.missing.length} missing`, 'warning') : chip('complete', 'ok')), m.missing.length ? h('span', { class: 'cov-missing', title: m.missing.join(', '), text: ` ${m.missing.slice(0, 6).join(', ')}${m.missing.length > 6 ? ', …' : ''}` }) : null)))));
}

function filesTable(entries) {
  if (!entries.length) return h('p', { class: 'empty-note', text: state.scanError ? state.scanError.message : 'No files scanned yet.' });
  const masters = state.scan?.masters ?? [];
  const drawn = drawnMasters(masters);
  const cov = coverageMap(allDiagnostics(), masters);
  const issue = (e) => e.mapping.kind === 'unmapped' || coverageOf(cov, e.stem, e.glyph_name).length > 0;
  const rows = diagUi.onlyUnmapped ? entries.filter(issue) : entries;
  const folders = weightFolders(masters);
  if (!rows.length) return h('div', {}, folders, h('p', { class: 'empty-note', text: drawn.length ? 'Every file maps to a character and every weight has its drawing.' : 'Every file maps to a character.' }));
  return h('div', {}, folders, h('table', { class: 'files' },
    h('thead', {}, h('tr', {}, h('th', { scope: 'col', text: 'File' }), h('th', { scope: 'col', text: 'Maps to' }), h('th', { scope: 'col', text: 'Glyph name' }),
      drawn.map((m) => h('th', { scope: 'col', text: `${m.name} ${m.weight}` })), h('th', { scope: 'col' }, h('span', { class: 'sr-only', text: 'Actions' })))),
    h('tbody', {}, rows.map((e) => {
      const key = items.find((i) => i.stem === e.stem)?.key ?? (state.cfg.glyphs[e.stem]?.ignore ? e.stem : null);
      const mine = coverageOf(cov, e.stem, e.glyph_name);
      return h('tr', { class: e.mapping.kind === 'unmapped' ? 'row-warn' : '' },
        h('td', { class: 'mono', title: e.file, text: basename(e.file) }),
        h('td', {}, e.mapping.kind === 'unmapped' ? chip('Unmapped', 'warning') : null, ' ', mappingLabel(e.mapping)),
        h('td', { class: 'mono', text: e.glyph_name }),
        drawn.map((m) => h('td', {}, covChip(m.name, mine.find(([n]) => n === m.name)?.[1]))),
        h('td', {}, key ? h('button', { type: 'button', class: 'btn btn-quiet btn-sm', onclick: () => selectGlyph(key), 'aria-label': `Go to glyph ${e.stem}`, text: 'Go to glyph' }) : null));
    }))));
}
