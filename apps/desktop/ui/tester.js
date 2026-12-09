// Live tester: loads a freshly built font into a FontFace and renders editable sample text.
import { state, on } from './state.js';
import { fontStack } from './fontstack.js';
import { h, joinPath, toast, fmtBytes } from './ui.js';
import { SAMPLES } from './schema.js';
import { readFontBytes, asError } from './api.js';

let ctx; // { goto, runBuild }
let root;
const el = {};
let seq = 0;
let face = null;
let familyName = null; // the name we gave `new FontFace` (the face's own getter comes back quoted from WebKit, so it is never used)
let loadedPath = null;
const PREFER = ['ttf', 'otf', 'woff2', 'woff'];

export function mountTester(container, context) {
  ctx = context;
  root = container;
  on('project', () => { dropFace(); loadedPath = null; render(); });
  on('tester-font', () => { loadedPath = null; });
  on('preview', () => { if (el.samples?.isConnected) renderSamples(); });
  render();
}

/** Called each time the Test view is opened (the font is only loaded then). */
export function showTester() { render(); }

function dropFace() {
  if (face) { document.fonts.delete(face); face = null; familyName = null; }
}

const fontArtifacts = () => (state.build.report?.artifacts ?? []).filter((a) => a.format && PREFER.includes(a.format)).sort((a, b) => PREFER.indexOf(a.format) - PREFER.indexOf(b.format));

function render() {
  const arts = fontArtifacts();
  const head = h('header', { class: 'panel-head' }, h('h2', { text: 'Test' }), h('p', { class: 'blurb', text: 'Type with the font you just built. It is loaded straight from the output folder.' }));
  if (!arts.length) {
    root.replaceChildren(h('div', { class: 'tester-layout' }, head, h('div', { class: 'empty-state' },
      h('h3', { text: 'Build the font to try it here' }),
      h('p', { text: 'The tester loads the TTF, OTF, WOFF or WOFF2 file from your last build.' }),
      h('button', { type: 'button', class: 'btn btn-primary', onclick: () => ctx.runBuild(), text: 'Build font' }))));
    return;
  }
  const text = state.tester.text ?? SAMPLES[0].text;
  el.area = h('textarea', { class: 'tester-area', id: 'tester-text', spellcheck: false, rows: 4, value: text, 'aria-label': 'Sample text', oninput: (e) => { state.tester.text = e.target.value; } });
  el.compare = h('div', { class: 'tester-compare', 'aria-hidden': 'true', hidden: true });
  el.size = h('input', { type: 'range', id: 'tester-size', min: 12, max: 240, step: 1, value: state.tester.size, 'aria-valuetext': `${state.tester.size} pixels`,
    oninput: (e) => { state.tester.size = Number(e.target.value); applySize(); } });
  el.sizeOut = h('output', { for: 'tester-size', class: 'mono' });
  el.fmt = h('select', { id: 'tester-fmt', 'aria-label': 'Font file', onchange: () => load(arts.find((a) => a.file_name === el.fmt.value)) }, arts.map((a) => h('option', { value: a.file_name, text: `${a.format.toUpperCase()} · ${a.file_name}` })));
  el.status = h('p', { class: 'help', role: 'status', id: 'tester-status' });
  el.samples = h('div', { class: 'chips', role: 'group', 'aria-label': 'Sample text' });
  el.cmp = h('input', { type: 'checkbox', id: 'tester-cmp', onchange: () => { el.compare.hidden = !el.cmp.checked; applySize(); } });
  root.replaceChildren(h('div', { class: 'tester-layout' }, head,
    h('div', { class: 'tester-controls' },
      h('label', { class: 'inline', for: 'tester-fmt' }, 'Font', el.fmt),
      h('label', { class: 'inline', for: 'tester-size' }, 'Size', el.size, el.sizeOut),
      h('label', { class: 'check', for: 'tester-cmp' }, el.cmp, h('span', { text: 'Compare with a system font' }))),
    el.samples, el.status,
    h('div', { class: 'tester-stage' }, el.area, el.compare)));
  renderSamples();
  applySize();
  load(arts[0]);
}

function renderSamples() {
  if (!el.samples) return;
  const all = (state.preview?.glyphs ?? []).flatMap((g) => (g.generated ? [] : g.codepoints)).sort((a, b) => a - b);
  const sets = [...SAMPLES];
  if (all.length) sets.push({ id: 'all', label: 'Every glyph', text: all.map((c) => String.fromCodePoint(c)).join(' ') });
  el.samples.replaceChildren(...sets.map((s) => h('button', { type: 'button', class: 'chip chip-btn', onclick: () => { el.area.value = s.text; state.tester.text = s.text; el.compare.textContent = s.text; el.area.focus(); }, text: s.label })));
}

function applySize() {
  const s = state.tester.size;
  el.area.style.fontSize = `${s}px`;
  el.compare.style.fontSize = `${s}px`;
  el.compare.textContent = el.area.value;
  el.size.setAttribute('aria-valuetext', `${s} pixels`);
  el.sizeOut.textContent = `${s} px`;
}

function setStatus(text, bad = false) {
  el.status.textContent = text;
  el.status.classList.toggle('err', bad);
  el.status.setAttribute('role', bad ? 'alert' : 'status');
}

/** Point the sample text (and nothing else) at the loaded face. */
function useFace(art, size = art.size) {
  el.area.style.fontFamily = fontStack(familyName);
  setStatus(`Loaded ${art.file_name} (${fmtBytes(size)})`);
}

async function load(art) {
  const r = state.build.report;
  const my = ++seq;
  const path = joinPath(r.output_dir, art.file_name);
  if (path === loadedPath && face) { useFace(art); return; }
  setStatus(`Loading ${art.file_name}…`);
  try {
    const bytes = await readFontBytes(path);
    if (my !== seq) return;
    const name = `MyFonty Test ${my}`;
    const next = new FontFace(name, bytes);
    await next.load();
    if (my !== seq) return;
    dropFace();
    document.fonts.add(next);
    face = next;
    familyName = name;
    loadedPath = path;
    useFace(art, bytes.byteLength);
  } catch (e) {
    if (my !== seq) return;
    const err = asError(e);
    setStatus(`Could not load ${art.file_name}: ${err.message}`, true);
    toast('The font file could not be loaded for testing.', 'error');
  }
}
