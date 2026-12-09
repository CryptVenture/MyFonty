// The Italics settings section (below the generated fields): what an italic companion is, the folder
// of drawn italic glyphs, how much of it is drawn, and the lean detection. The rules (angle range,
// default, what the lean of a font is) come from the backend; this file only draws them.
import { state, on } from './state.js';
import { h } from './ui.js';
import { pickFolder, detectItalicLean, asError } from './api.js';
import { validateItalic, coverage, shortList, leanSummary, italicOn, italicPreviewConfig } from './italics.js';

let ctx;
let host;
let detection = null; // last answer of detect_italic_lean (cleared when the project changes)
let detecting = false;
let detectError = null;

/** @param {{edited(kind: string, path?: string): void, openSettings(id: string): void, goto(view: string): void, setItalicPreview(on: boolean): void}} context */
export function italicsEditor(context) {
  ctx = context;
  host = h('div', { class: 'italics-editor' });
  paint();
  // The numbers arrive after a preview (the scan); never repaint while typing in the folder box.
  const refresh = () => { if (host?.isConnected && !host.contains(document.activeElement)) paint(); };
  on('preview', refresh);
  on('cfg-changed', refresh);
  on('project', () => { detection = null; detectError = null; });
  return host;
}

const changed = (path) => ctx.edited('config', path);
const defaults = () => state.italicDefaults ?? undefined;

function paint() {
  const cfg = state.cfg;
  if (!cfg) return;
  const v = validateItalic(cfg, defaults());
  host.replaceChildren(
    whatIsIt(cfg, v),
    ...(italicOn(cfg) ? [folderCard(cfg, v), leanCard(cfg, v), seeCard()] : []));
}

/** Two different things share the word italic: say which is which, and flag a clash. */
function whatIsIt(cfg, v) {
  return h('section', { class: 'group weights-card', 'aria-labelledby': 'it-what-h' },
    h('h3', { class: 'weights-h', id: 'it-what-h', text: 'Italic companion or italic font?' }),
    h('p', { class: 'help', text: 'An italic companion is a second half of the family: for every weight you build, an italic version next to it. A font that is itself italic (Style, “This font is itself italic”) is a single font marked as italic; use that when everything you drew already leans.' }),
    v.conflict
      ? h('div', { class: 'banner banner-error', role: 'alert' },
        h('span', { text: v.conflict }),
        h('button', { type: 'button', class: 'btn btn-sm', text: 'Turn off “This font is itself italic”',
          onclick: () => { cfg.style.italic = false; changed('style.italic'); ctx.openSettings('italics'); } }))
      : null);
}

function folderCard(cfg, v) {
  const it = cfg.italic;
  const input = h('input', { type: 'text', id: 'it-dir', value: it.dir ?? '', autocomplete: 'off', spellcheck: false, placeholder: 'No folder: every glyph is slanted from the upright', 'aria-describedby': 'it-dir-h it-dir-e',
    oninput: (e) => { it.dir = e.target.value === '' ? null : e.target.value; changed('italic.dir'); recheck(); } });
  const browse = h('button', { type: 'button', class: 'btn', text: 'Choose…', onclick: async () => {
    // The dialog opens next to the upright folder. Choosing it here is what lets the app show the folder in your file manager.
    const dir = await pickFolder('Folder of drawn italic glyphs', cfg.input.dir).catch(() => null);
    if (dir) { it.dir = dir; input.value = dir; changed('italic.dir'); paint(); }
  } });
  const clear = h('button', { type: 'button', class: 'btn btn-quiet', text: 'Clear', disabled: it.dir == null, onclick: () => { it.dir = null; changed('italic.dir'); paint(); } });
  return h('section', { class: 'group weights-card', 'aria-labelledby': 'it-dir-h2' },
    h('h3', { class: 'weights-h', id: 'it-dir-h2', text: 'Drawn italic glyphs (optional)' }),
    h('div', { class: 'field wide' },
      h('label', { for: 'it-dir', text: 'Folder' }),
      h('div', { class: 'dir-row' }, input, browse, clear),
      h('p', { class: 'help', id: 'it-dir-h', text: 'Draw some or all of the glyphs as an italic (same file names as the upright folder). A glyph you drew is used as it is; every glyph you did not draw is slanted from the upright. Drawn glyphs follow every weight too.' }),
      h('p', { class: 'help err', id: 'it-dir-e', role: 'alert', 'data-err': 'dir', text: v.dir ?? '' })),
    coverageBox());
}

/** The numbers behind the folder: how many glyphs are drawn, which are slanted instead. */
function coverageBox() {
  const c = coverage(state.scan?.italic);
  if (!c) return h('p', { class: 'help', role: 'status', text: 'Coverage appears once the glyphs are read.' });
  const fb = shortList(c.fallback);
  const extra = shortList(c.extra);
  return h('div', { class: 'italic-coverage', role: 'status', 'aria-label': 'Italic coverage' },
    h('p', { class: 'cov-line' },
      h('strong', { text: `${c.drawn} drawn` }), ' / ', h('strong', { text: `${c.synthesized} synthesized` }),
      h('span', { class: 'unit', text: ` of ${c.total} glyphs` })),
    c.hasFolder && c.fallback.length
      ? h('div', { class: 'cov-fallbacks' },
        h('span', { class: 'lbl', text: 'Slanted from the upright because there is no drawing:' }),
        h('span', { class: 'cov-list' }, fb.shown.map((s) => h('span', { class: 'chip chip-info', text: s })), fb.more ? h('span', { class: 'chip', text: `+${fb.more} more` }) : null))
      : null,
    c.extra.length
      ? h('p', { class: 'help', text: `Not in the upright folder, so not used: ${extra.shown.join(', ')}${extra.more ? `, +${extra.more} more` : ''}.` })
      : null,
    ...(state.scan.italic.diagnostics ?? []).map((d) => h('p', { class: `help${d.severity === 'warning' ? ' err' : ''}`, text: d.message })));
}

function leanCard(cfg, v) {
  const d = defaults();
  const button = h('button', { type: 'button', class: 'btn', id: 'it-detect', disabled: detecting, text: detecting ? 'Measuring…' : 'Measure the lean of my glyphs', onclick: async () => {
    detecting = true; detectError = null; paint();
    try { detection = await detectItalicLean(italicPreviewConfig(state.cfg, d)); } catch (e) { detection = null; detectError = asError(e); }
    detecting = false; paint();
  } });
  return h('section', { class: 'group weights-card', 'aria-labelledby': 'it-lean-h' },
    h('h3', { class: 'weights-h', id: 'it-lean-h', text: 'Lean' }),
    h('p', { class: 'help', text: 'Already-slanted glyphs (a script, a brush face) must not be slanted twice. MyFonty can measure the lean of your upright glyphs and of the drawn italic ones, and suggest an angle.' }),
    h('p', { class: 'help err', role: 'alert', 'data-err': 'angle', text: v.angle ?? '' }),
    h('div', { class: 'weights-actions' }, button,
      detection ? h('button', { type: 'button', class: 'btn', text: `Use ${detection.suggested}°`, onclick: () => { cfg.italic.angle = detection.suggested; changed('italic.angle'); ctx.openSettings('italics'); } }) : null),
    detection ? h('p', { class: 'help', role: 'status', text: leanSummary(detection) }) : null,
    detectError ? h('p', { class: 'help err', role: 'alert', text: detectError.message }) : null);
}

function seeCard() {
  return h('section', { class: 'group weights-card', 'aria-labelledby': 'it-see-h' },
    h('h3', { class: 'weights-h', id: 'it-see-h', text: 'See it' }),
    h('p', { class: 'help', text: 'The Glyphs view has an Upright / Italic switch. The italic you see there is exactly what a build writes, at any weight.' }),
    h('div', { class: 'weights-actions' },
      h('button', { type: 'button', class: 'btn', text: 'Show the italic glyphs', onclick: () => { ctx.setItalicPreview(true); ctx.goto('glyphs'); } })));
}

/** Re-check and show the messages without rebuilding (keeps the focus while typing). */
function recheck() {
  const v = validateItalic(state.cfg, defaults());
  host.querySelectorAll('[data-err]').forEach((p) => { p.textContent = v[p.dataset.err] ?? ''; });
}
