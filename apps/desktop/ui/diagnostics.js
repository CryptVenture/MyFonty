// Diagnostics: merging, linking to glyphs, and the list component used by Glyphs and Build views.
import { state } from './state.js';
import { h, stemOf, chip, severityLabel, SEVERITIES, basename } from './ui.js';

export function allDiagnostics() {
  const out = [];
  const seen = new Set();
  for (const d of [...(state.preview?.diagnostics ?? []), ...(state.scan?.diagnostics ?? []), ...(state.previewError?.diagnostics ?? [])]) {
    const k = `${d.code}|${d.message}|${d.file ?? ''}|${d.glyph ?? ''}`;
    if (!seen.has(k)) { seen.add(k); out.push(d); }
  }
  return out;
}

export function countBySeverity(diags) {
  const c = { error: 0, warning: 0, info: 0 };
  for (const d of diags) c[d.severity] = (c[d.severity] ?? 0) + 1;
  return c;
}

/** Glyph key (see glyphs.js `keyOf`) a diagnostic points at, or null. */
export function targetKey(d, items) {
  if (d.glyph) {
    const hit = items.find((i) => i.g.name === d.glyph || i.stem === d.glyph);
    if (hit) return hit.key;
  }
  if (d.file) {
    const stem = stemOf(d.file);
    const hit = items.find((i) => i.stem === stem);
    if (hit) return hit.key;
  }
  return null;
}

/** A list of diagnostics; `onJump(key)` is offered when the diagnostic resolves to a glyph. */
export function diagList(diags, { items = [], onJump, filter } = {}) {
  const shown = diags.filter((d) => !filter || filter.has(d.severity));
  if (!shown.length) return h('p', { class: 'empty-note', text: 'Nothing to report.' });
  const sorted = [...shown].sort((a, b) => SEVERITIES.indexOf(a.severity) - SEVERITIES.indexOf(b.severity));
  return h('ul', { class: 'diag-list' }, sorted.map((d) => {
    const key = onJump ? targetKey(d, items) : null;
    const where = d.glyph || (d.file ? basename(d.file) : '');
    return h('li', { class: `diag diag-${d.severity}` },
      chip(severityLabel[d.severity] ?? d.severity, d.severity),
      h('code', { class: 'diag-code', text: d.code }),
      h('span', { class: 'diag-msg' }, d.message, where ? h('span', { class: 'diag-where', text: ` (${where})` }) : null),
      key ? h('button', { type: 'button', class: 'btn btn-quiet btn-sm', onclick: () => onJump(key), 'aria-label': `Go to glyph ${where}`, text: 'Go to glyph' }) : null);
  }));
}
