// Settings: forms generated from schema.js. Values bind straight to the Config JSON.
import { state, on, getPath, setPath } from './state.js';
import { h, clear, svgEl, esc, modal } from './ui.js';
import { needsOverwriteConfirm, presetFields, optionById } from './package.js';
import { SECTIONS, FORMATS, findField } from './schema.js';
import { pickFolder, pickFile, licenseOptions, recognizeLicense } from './api.js';
import { GUIDES, metricsOf } from './glyphart.js';
import { safePath } from './ui.js';
import { spacingPanel } from './kerning.js';
import { spacingStrip } from './spacing.js';
import { weightsEditor } from './weightseditor.js';
import { italicsEditor } from './italicseditor.js';

let ctx; // { edited(kind, path), openSettings }
let root;
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
let resetters = [];

export function mountSettings(container, context) {
  ctx = context;
  root = container;
  on('project', render);
  on('settings-section', render);
  on('preview', refreshDiagram);
  loadCatalog();
}

export function render() {
  if (!state.cfg) return;
  resetters = [];
  const sec = SECTIONS.find((s) => s.id === state.settingsSection) ?? SECTIONS[0];
  const nav = h('div', { class: 'subnav', role: 'tablist', 'aria-label': 'Settings sections', 'aria-orientation': 'vertical',
    onkeydown: (e) => {
      const tabs = [...nav.querySelectorAll('[role=tab]')];
      const i = tabs.indexOf(document.activeElement);
      const n = { ArrowDown: 1, ArrowUp: -1 }[e.key];
      if (i >= 0 && n) { e.preventDefault(); const t = tabs[(i + n + tabs.length) % tabs.length]; t.focus(); t.click(); }
    } },
    SECTIONS.map((s) => h('button', { type: 'button', role: 'tab', id: `st-${s.id}`, 'aria-selected': String(s.id === sec.id), 'aria-controls': 'settings-panel', tabIndex: s.id === sec.id ? 0 : -1,
      onclick: () => { if (state.settingsSection !== s.id) { state.settingsSection = s.id; render(); nav.querySelector(`#st-${s.id}`)?.focus(); } }, text: s.title })));

  const panel = h('section', { class: 'settings-panel', id: 'settings-panel', role: 'tabpanel', 'aria-labelledby': `st-${sec.id}`, tabIndex: -1 },
    h('header', { class: 'panel-head' }, h('h2', { text: sec.title }), h('p', { class: 'blurb', text: sec.blurb })));
  if (sec.diagram) panel.append(diagram());
  if (sec.custom === 'spacing') panel.append(spacingStrip({ ctx, id: 'sp-strip', title: 'Preview text' }));
  if (sec.custom === 'weights') panel.append(weightsEditor(ctx));
  for (const g of sec.groups) {
    panel.append(h('fieldset', { class: 'group' }, h('legend', { text: g.title }), h('div', { class: 'fields' }, g.fields.map(field))));
  }
  if (sec.custom === 'spacing') panel.append(spacingPanel(ctx));
  if (sec.custom === 'italics') panel.append(italicsEditor(ctx));
  root.replaceChildren(h('div', { class: 'settings-layout' }, nav, panel));
  syncResets();
  refreshDiagram();
}

// ---- field plumbing ---------------------------------------------------------------------------------

const CODE_RE = /^MF\d{3}$/;
const read = (path) => getPath(state.cfg, path);
function write(path, value) {
  setPath(state.cfg, path, value);
  syncResets();
  refreshDiagram();
  ctx.edited('config', path);
  if (path === 'names.license' || path === 'names.license_url') syncLicenses();
}
function syncResets() { for (const r of resetters) r(); }

// ---- licence drop-down: the catalog and the recognition come from the backend (core) ------------------

let catalog = null;
const licenseSyncs = new Set();
async function loadCatalog() {
  catalog = await licenseOptions().catch(() => []);
  syncLicenses();
}
function syncLicenses() {
  for (const f of [...licenseSyncs]) { if (!f.el.isConnected) licenseSyncs.delete(f); else f(); }
}


/** The same field controls as the Settings forms, for other views (the Build view's metadata card).
 *  Edits go through the same `write()`, so they mark the project edited exactly like Settings does. */
export function fieldsFor(paths) {
  return paths.map((p) => field(findField(p), { reset: false, idPrefix: 'b-' }));
}

function field(spec, { reset: withReset = true, idPrefix = '' } = {}) {
  const id = `${idPrefix}f-${spec.path.replace(/\./g, '-')}`;
  const control = makeControl(spec, id);
  const helpId = `${id}-h`;
  const help = spec.help ? h('p', { class: 'help', id: helpId, text: spec.help }) : null;
  if (help && control.input) control.input.setAttribute('aria-describedby', `${helpId} ${id}-e`);
  const def = state.defaults ? getPath(state.defaults, spec.path) : undefined;
  const canReset = withReset && def !== undefined && spec.type !== 'dir' && spec.path !== 'names.family';
  const reset = canReset ? h('button', { type: 'button', class: 'btn btn-quiet btn-sm reset', hidden: true, 'aria-label': `Reset ${spec.label} to default`, text: 'Reset',
    onclick: () => { write(spec.path, structuredClone(def)); render(); } }) : null;
  if (reset) resetters.push(() => { reset.hidden = same(read(spec.path), def); });

  const labelEl = spec.type === 'bool' ? null
    : h('label', { id: `${id}-lbl`, class: spec.type === 'cards' || spec.type === 'scale' || spec.type === 'formats' ? 'lbl' : '', for: control.focusId ?? id }, spec.label, spec.unit ? h('span', { class: 'unit', text: ` ${spec.unit}` }) : null);
  const err = h('p', { class: 'help err', id: `${id}-e`, role: 'alert' });
  control.setError = (m) => { err.textContent = m ?? ''; control.input?.toggleAttribute('aria-invalid', !!m); };
  return h('div', { class: `field field-${spec.type}${spec.wide ? ' wide' : ''}` },
    h('div', { class: 'field-head' }, labelEl, reset),
    control.el, help, err);
}

function makeControl(spec, id) {
  const { path } = spec;
  const cur = read(path);
  switch (spec.type) {
    case 'text': case 'opt-text': case 'textarea': {
      const opt = spec.type === 'opt-text';
      const tag = spec.type === 'textarea' ? 'textarea' : 'input';
      const input = h(tag, { id, value: cur ?? '', placeholder: spec.placeholder, maxLength: spec.maxlength, inputMode: spec.inputmode, rows: tag === 'textarea' ? 3 : undefined,
        type: tag === 'input' ? 'text' : undefined, autocomplete: 'off', spellcheck: false,
        oninput: (e) => write(path, opt && e.target.value === '' ? null : e.target.value) });
      return { el: input, input };
    }
    case 'codes': {
      const show = (v) => (v ?? []).join(', ');
      const input = h('input', { id, type: 'text', value: show(cur), placeholder: spec.placeholder, autocomplete: 'off', spellcheck: false });
      input.oninput = (e) => {
        const parts = e.target.value.split(/[\s,;]+/).filter(Boolean).map((s) => s.toUpperCase());
        const bad = parts.find((p) => !CODE_RE.test(p));
        control.setError?.(bad ? `"${bad}" is not a diagnostic code (for example MF051).` : null);
        if (!bad) write(path, [...new Set(parts)]);
      };
      const control = { el: input, input };
      return control;
    }
    case 'number': case 'opt-number': {
      const opt = spec.type === 'opt-number';
      const c = {};
      const input = h('input', { id, type: 'number', inputMode: 'decimal', value: cur ?? '', min: spec.min, max: spec.max, step: spec.step ?? 1, placeholder: spec.placeholder,
        oninput: (e) => {
          const raw = e.target.value;
          if (raw === '' && opt) { c.setError(null); write(path, null); return; }
          let v = Number(raw);
          if (spec.int) v = Math.round(v);
          const bad = raw === '' || !Number.isFinite(v) || (spec.min != null && v < spec.min) || (spec.max != null && v > spec.max);
          c.setError(bad ? `Enter ${spec.int ? 'a whole number' : 'a number'}${spec.min != null ? ` from ${spec.min}` : ''}${spec.max != null ? ` to ${spec.max}` : ''}.` : null);
          if (!bad) write(path, v);
        },
        onblur: (e) => { if (e.target.hasAttribute('aria-invalid')) { e.target.value = read(path) ?? ''; c.setError(null); } } });
      c.el = input; c.input = input;
      return c;
    }
    case 'bool': {
      const input = h('input', { type: 'checkbox', id, checked: !!cur, onchange: (e) => write(path, e.target.checked) });
      return { el: h('label', { class: 'check', for: id }, input, h('span', { text: spec.label })), input };
    }
    case 'select': {
      const input = h('select', { id, onchange: (e) => write(path, e.target.value) },
        spec.options.map((o) => h('option', { value: o.value, selected: o.value === cur, text: o.label })));
      return { el: input, input };
    }
    case 'slider': {
      // The angle's range is the core's (`italic_defaults`); the schema only holds what is used until it answers.
      const bounds = spec.path === 'italic.angle' && state.italicDefaults ? { min: state.italicDefaults.min_angle, max: state.italicDefaults.max_angle } : spec;
      const out = h('output', { class: 'slider-out', for: id, text: `${cur}${spec.unit ?? ''}` });
      const input = h('input', { id, type: 'range', min: bounds.min, max: bounds.max, step: spec.step, value: cur,
        oninput: (e) => { const v = Number(e.target.value); out.textContent = `${v}${spec.unit ?? ''}`; write(path, v); } });
      return { el: h('div', { class: 'slider-row' }, h('span', { class: 'slider-end', 'aria-hidden': 'true', text: bounds.min }), input, h('span', { class: 'slider-end', 'aria-hidden': 'true', text: bounds.max }), out), input };
    }
    case 'cards': {
      const name = `r-${id}`;
      const wrap = h('div', { class: 'cards', role: 'radiogroup', 'aria-labelledby': `${id}-lbl` });
      for (const o of spec.options) {
        const rid = `${id}-${o.value}`;
        wrap.append(h('label', { class: 'card', for: rid },
          h('input', { type: 'radio', name, id: rid, value: o.value, checked: o.value === cur, onchange: () => write(path, o.value) }),
          h('span', { class: 'card-title', text: o.label }), h('span', { class: 'card-help', text: o.help })));
      }
      return { el: wrap, focusId: `${id}-${cur}`, input: null };
    }
    case 'scale': {
      const fixed = typeof cur === 'object' && cur !== null;
      const c = {};
      const num = h('input', { type: 'number', id: `${id}-n`, 'aria-label': 'Font units per SVG unit', min: 0.001, step: 0.01, value: fixed ? cur.fixed : '', disabled: !fixed,
        oninput: (e) => {
          const v = Number(e.target.value);
          const bad = !Number.isFinite(v) || v <= 0;
          c.setError(bad ? 'Enter a number greater than 0.' : null);
          if (!bad) write(path, { fixed: v });
        } });
      const sel = h('select', { id, onchange: (e) => {
        const isFixed = e.target.value === 'fixed';
        num.disabled = !isFixed;
        if (isFixed) { num.value = num.value || '1'; write(path, { fixed: Number(num.value) }); num.focus(); } else { num.value = ''; c.setError(null); write(path, 'auto'); }
      } }, h('option', { value: 'auto', selected: !fixed, text: 'Automatic (from cap height)' }), h('option', { value: 'fixed', selected: fixed, text: 'Fixed' }));
      c.el = h('div', { class: 'scale-row' }, sel, num, h('span', { class: 'unit', text: 'units per SVG unit' }));
      c.input = sel;
      return c;
    }
    case 'dir': {
      const input = h('input', { id, type: 'text', value: cur ?? '', autocomplete: 'off', spellcheck: false,
        oninput: (e) => write(path, e.target.value) });
      const browse = h('button', { type: 'button', class: 'btn', text: 'Choose…', onclick: async () => {
        const dir = await pickFolder(spec.label).catch(() => null);
        if (dir) { input.value = dir; write(path, dir); }
      } });
      return { el: h('div', { class: 'dir-row' }, input, browse), input };
    }
    case 'formats': {
      const boxes = h('div', { class: 'formats', role: 'group', 'aria-labelledby': `${id}-lbl` });
      const warn = h('p', { class: 'help err', role: 'alert' });
      const sync = () => { warn.textContent = read(path).length ? '' : 'Select at least one format to build.'; };
      for (const f of FORMATS) {
        const fid = `${id}-${f.value}`;
        boxes.append(h('label', { class: 'format', for: fid },
          h('input', { type: 'checkbox', id: fid, checked: cur.includes(f.value), onchange: (e) => {
            const set = new Set(read(path));
            e.target.checked ? set.add(f.value) : set.delete(f.value);
            write(path, FORMATS.map((x) => x.value).filter((v) => set.has(v)));
            sync();
          } }),
          h('span', { class: 'format-name', text: f.label }), h('span', { class: 'format-help', text: f.help })));
      }
      sync();
      return { el: h('div', {}, boxes, warn), focusId: `${id}-${FORMATS[0].value}`, input: null };
    }
    case 'license': {
      let shown = 'custom';
      let seq = 0;
      const sel = h('select', { id });
      const fill = () => {
        const list = catalog?.length ? catalog : [{ id: 'custom', label: 'Custom (write my own text)' }];
        sel.replaceChildren(...list.map((o) => h('option', { value: o.id, text: o.label })));
        sel.value = shown;
      };
      const sync = async () => {
        const my = ++seq;
        const id_ = await recognizeLicense(read('names.license') ?? '', read('names.license_url') ?? '').catch(() => null);
        if (my !== seq) return;
        shown = id_ ?? 'custom';
        fill();
      };
      sync.el = sel;
      licenseSyncs.add(sync);
      fill();
      sync();
      sel.onchange = async () => {
        const next = optionById(catalog ?? [], sel.value);
        const fields = presetFields(next);
        if (!fields) { shown = sel.value; return; }
        if (needsOverwriteConfirm(state.cfg.names, optionById(catalog, shown), next)) {
          const ok = await modal({ title: 'Replace the license text?', body: h('p', { text: `The license text and URL you wrote are replaced by the standard ones for “${next.label}”.` }),
            buttons: [{ label: 'Keep mine', value: 'no' }, { label: 'Replace', value: 'yes', primary: true }] });
          if (ok !== 'yes') { fill(); return; }
        }
        shown = next.id;
        write('names.license', fields.license);
        write('names.license_url', fields.license_url);
        for (const [name, v] of [['f-names-license', fields.license], ['f-names-license_url', fields.license_url]]) {
          for (const pre of ['', 'b-']) { const el = document.getElementById(pre + name); if (el) el.value = v; }
        }
        sync();
      };
      return { el: sel, input: sel };
    }
    case 'file': {
      const input = h('input', { id, type: 'text', readOnly: true, value: cur ?? '', placeholder: 'Built-in text' });
      const set = (v) => { input.value = v ?? ''; write(path, v); };
      return { el: h('div', { class: 'dir-row' }, input,
        h('button', { type: 'button', class: 'btn', text: 'Choose…', onclick: async () => { const f = await pickFile(spec.label).catch(() => null); if (f) set(f); } }),
        h('button', { type: 'button', class: 'btn btn-quiet', text: 'Clear', onclick: () => set(null) })), input };
    }
    case 'files': {
      const list = h('ul', { class: 'artifacts', id });
      const draw = () => {
        const files = read(path) ?? [];
        list.replaceChildren(...files.map((f, i) => h('li', { class: 'artifact' }, h('span', { class: 'art-name', title: f, text: f }),
          h('button', { type: 'button', class: 'btn btn-quiet btn-sm', 'aria-label': `Remove ${f}`, text: 'Remove', onclick: () => { write(path, files.filter((_, j) => j !== i)); draw(); } }))));
      };
      draw();
      const add = h('button', { type: 'button', class: 'btn', text: 'Add file…', onclick: async () => {
        const f = await pickFile(spec.label).catch(() => null);
        if (f && !(read(path) ?? []).includes(f)) { write(path, [...(read(path) ?? []), f]); draw(); }
      } });
      return { el: h('div', {}, list, add), focusId: id, input: null };
    }
    default:
      return { el: h('span', { text: `Unsupported field type ${spec.type}` }), input: null };
  }
}

// ---- metrics diagram ----------------------------------------------------------------------------------

let diagramEl = null;
function diagram() {
  diagramEl = h('figure', { class: 'metrics-fig' });
  return diagramEl;
}

function refreshDiagram() {
  if (!diagramEl || !diagramEl.isConnected || !state.cfg) return;
  const m = state.cfg.metrics;
  const pv = state.preview;
  const asc = Math.max(m.ascent, 1), desc = Math.max(m.descent, 0), cap = m.cap_height;
  const xh = pv?.x_height || 0;
  const H = 200, top = 14;
  const k = H / (asc + desc || 1);
  const y = (v) => top + (asc - v) * k;
  const rows = [
    ['Ascent', asc, 'g-edge'], ['Cap height', cap, 'g-cap'], ...(xh ? [['x-height', xh, 'g-xh']] : []), ['Baseline', 0, 'g-base'], ['Descent', -desc, 'g-edge'],
  ];
  const W = 470;
  const glyph = (cp, x0) => {
    const g = pv?.glyphs.find((gl) => gl.codepoints.includes(cp));
    if (!g || !g.path_d) return '';
    return `<g transform="translate(${x0} ${y(0)}) scale(${k})"><path class="g-ink" d="${esc(safePath(g.path_d))}"/></g>`;
  };
  const lines = rows.map(([label, v, cls]) => `<line class="${cls}" x1="150" x2="${W}" y1="${y(v)}" y2="${y(v)}"/><text class="g-text" x="144" y="${y(v) + 4}" text-anchor="end">${esc(label)} ${v}</text>`).join('');
  diagramEl.replaceChildren(
    svgEl(`<svg viewBox="0 0 ${W} ${H + top * 2}" role="img" aria-label="Vertical metrics: ascent ${asc}, cap height ${cap}, baseline 0, descent ${-desc}" class="metrics-svg">${lines}${glyph(0x48, 165)}${glyph(0x78, 320)}</svg>`),
    h('figcaption', { text: pv ? 'Live: your own H and x against these lines.' : 'The lines follow your settings. Your glyphs appear here once the preview loads.' }),
  );
}
