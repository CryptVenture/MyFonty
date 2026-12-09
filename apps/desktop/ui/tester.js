// Live tester: loads a freshly built font into a FontFace and renders editable sample text.
import { state, on } from './state.js';
import { fontStack } from './fontstack.js';
import { h, joinPath, toast, fmtBytes } from './ui.js';
import { SAMPLES } from './schema.js';
import { readFontBytes, asError } from './api.js';
import { testerPlan, wghtSetting, faceWeight } from './weights.js';

let ctx; // { goto, runBuild }
let root;
const el = {};
let seq = 0;
let face = null;
let familyName = null; // the name we gave `new FontFace` (the face's own getter comes back quoted from WebKit, so it is never used)
let loadedPath = null;

export function mountTester(container, context) {
  ctx = context;
  root = container;
  on('project', () => { dropFace(); loadedPath = null; render(); });
  on('tester-font', () => { loadedPath = null; italic = false; });
  on('preview', () => { if (el.samples?.isConnected) renderSamples(); });
  render();
}

/** Called each time the Test view is opened (the font is only loaded then). */
export function showTester() { render(); }

function dropFace() {
  if (face) { document.fonts.delete(face); face = null; familyName = null; }
}

let plan = null;
let weight = null; // variable font: current wght
let italic = false; // the italic half of the family is being tried (only when the build has one)
const fontArtifacts = () => (plan = testerPlan(state.build.report ?? { artifacts: [] }), plan.mode === 'single' ? plan.files : plan.mode === 'variable' ? plan.files : plan.instances.flatMap((i) => i.files));
/** The files of the style being tried: upright or italic, of the chosen instance for a set of static styles. */
const filesNow = () => {
  if (plan.mode === 'instances') {
    const i = plan.instances.find((x) => x.name === el.inst?.value) ?? plan.instances[0];
    return italic && i.italicFiles.length ? i.italicFiles : i.files;
  }
  return italic && plan.italicFiles.length ? plan.italicFiles : plan.files;
};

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
  const fileOptions = (list) => list.map((a) => h('option', { value: a.file_name, text: `${a.format.toUpperCase()} · ${a.file_name}` }));
  if (!plan.hasItalic) italic = false;
  el.fmt = h('select', { id: 'tester-fmt', 'aria-label': 'Font file', onchange: () => load(filesNow().find((a) => a.file_name === el.fmt.value)) }, fileOptions(plan.mode === 'instances' ? plan.instances[0].files : filesNow()));
  el.weightRow = null;
  if (plan.mode === 'variable') {
    const [lo, hi] = plan.range;
    weight = Math.min(hi, Math.max(lo, weight ?? state.cfg?.style.weight ?? lo));
    el.wght = h('input', { type: 'range', id: 'tester-wght', min: lo, max: hi, step: 1, value: weight, 'aria-valuetext': `weight ${weight}`,
      oninput: (e) => { weight = Number(e.target.value); applyWeight(); } });
    el.wghtOut = h('output', { for: 'tester-wght', class: 'mono' });
    el.weightRow = h('label', { class: 'inline', for: 'tester-wght' }, 'Weight', el.wght, el.wghtOut);
  } else if (plan.mode === 'instances') {
    el.inst = h('select', { id: 'tester-inst', 'aria-label': 'Style',
      onchange: () => {
        const list = filesNow();
        el.fmt.replaceChildren(...fileOptions(list));
        load(list[0]);
      } }, plan.instances.map((i) => h('option', { value: i.name, text: `${i.name} · ${i.weight}` })));
    el.weightRow = h('label', { class: 'inline', for: 'tester-inst' }, 'Style', el.inst);
  }
  el.status = h('p', { class: 'help', role: 'status', id: 'tester-status' });
  el.samples = h('div', { class: 'chips', role: 'group', 'aria-label': 'Sample text' });
  el.italic = plan.hasItalic
    ? h('label', { class: 'check', for: 'tester-italic' },
      h('input', { type: 'checkbox', id: 'tester-italic', checked: italic, onchange: (e) => {
        italic = e.target.checked;
        const list = filesNow();
        el.fmt.replaceChildren(...fileOptions(list));
        load(list[0]);
      } }), h('span', { text: 'Italic' }))
    : null;
  el.cmp = h('input', { type: 'checkbox', id: 'tester-cmp', onchange: () => { el.compare.hidden = !el.cmp.checked; applySize(); } });
  root.replaceChildren(h('div', { class: 'tester-layout' }, head,
    h('div', { class: 'tester-controls' },
      el.weightRow,
      el.italic,
      h('label', { class: 'inline', for: 'tester-fmt' }, 'Font', el.fmt),
      h('label', { class: 'inline', for: 'tester-size' }, 'Size', el.size, el.sizeOut),
      h('label', { class: 'check', for: 'tester-cmp' }, el.cmp, h('span', { text: 'Compare with a system font' }))),
    el.samples, el.status,
    h('div', { class: 'tester-stage' }, el.area, el.compare)));
  renderSamples();
  applySize();
  load(filesNow()[0]);
}

/** Variable font: the slider sets the `wght` axis on the sample text (and the system-font comparison stays untouched). */
function applyWeight() {
  if (plan?.mode !== 'variable' || !el.wght) return;
  el.area.style.fontVariationSettings = wghtSetting(weight);
  el.wght.setAttribute('aria-valuetext', `weight ${weight}`);
  el.wghtOut.textContent = String(weight);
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
  el.area.style.fontStyle = italic ? 'italic' : 'normal';
  applyWeight();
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
    // A variable file gets the whole axis as its weight range, so `font-weight` agrees with the slider.
    // The face says it is the italic (or upright) one, so the browser uses the real drawings and never slants them again.
    const style = art.italic ? 'italic' : 'normal';
    const next = plan?.mode === 'variable' ? new FontFace(name, bytes, { weight: faceWeight(plan.range), style }) : new FontFace(name, bytes, { style });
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
