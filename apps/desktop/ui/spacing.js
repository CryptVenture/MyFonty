// Spacing strip: a line of text laid out from the preview (advances plus kerning) as plain SVG.
// Pure layout lives in spacinglayout.js. Everything is built with DOM APIs; text only ever reaches
// the page through textContent / setAttribute.
import { state, on } from './state.js';
import { h, safePath } from './ui.js';
import { layoutText, DEFAULT_SAMPLE } from './spacinglayout.js';

const KEY = 'myfonty.spacingText';
const NS = 'http://www.w3.org/2000/svg';
const svg = (tag, attrs = {}) => {
  const el = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, String(v));
  return el;
};

function sampleText() {
  if (state.spacingText == null) {
    let t = null;
    try { t = localStorage.getItem(KEY); } catch { /* storage unavailable */ }
    state.spacingText = t ?? DEFAULT_SAMPLE;
  }
  return state.spacingText;
}

/** The SVG for `text`, `size` px per em. Returns null without a preview. */
export function stripSvg(text, pv, size) {
  if (!pv) return null;
  const l = layoutText(text, pv);
  const pad = l.em * 0.1;
  const w = Math.max(l.width, l.em * 0.5) + pad * 2;
  const total = l.ascent + l.descent;
  const root = svg('svg', {
    class: 'sp-svg', viewBox: `${-pad} ${-l.ascent} ${w} ${total}`, role: 'img', focusable: 'false',
    width: Math.round((w / l.em) * size), height: Math.round((total / l.em) * size),
    'aria-label': text ? `Spacing preview: ${text}` : 'Spacing preview (empty)',
  });
  root.append(svg('line', { class: 'g-base', x1: -pad, x2: w - pad, y1: 0, y2: 0 }));
  for (const it of l.items) {
    const d = safePath(it.d);
    if (d) root.append(svg('path', { class: 'g-ink', d, transform: `translate(${it.x} 0)` }));
  }
  return root;
}

/**
 * `fixedText` (no input) is used by the glyph detail pane; without it the strip has a text field
 * whose value is remembered between sessions.
 */
export function spacingStrip({ id, title, fixedText = null, size = 56 }) {
  const scroller = h('div', { class: 'sp-scroll', role: 'region', tabIndex: 0, 'aria-label': `${title}, scrolls sideways` });
  const note = h('p', { class: 'help sp-note', hidden: true });
  const draw = () => {
    const text = fixedText ?? sampleText();
    const el = stripSvg(text, state.preview, size);
    scroller.replaceChildren(el ?? h('p', { class: 'empty-note', text: 'The preview appears here once your glyphs have loaded.' }));
    const pv = state.preview;
    const miss = pv ? [...new Set(Array.from(text).filter((c) => c !== ' ' && !pv.glyphs.some((g) => g.codepoints?.includes(c.codePointAt(0)))))] : [];
    note.hidden = !miss.length;
    note.textContent = miss.length ? `No glyph yet for: ${miss.join(' ')} (drawn as blank space).` : '';
  };
  const wrap = h('section', { class: `sp-strip${fixedText ? ' sp-compact' : ''}`, 'aria-label': title });
  if (!fixedText) {
    const input = h('input', { id: `${id}-in`, type: 'text', value: sampleText(), autocomplete: 'off', spellcheck: false, 'aria-describedby': `${id}-h`,
      oninput: (e) => {
        state.spacingText = e.target.value;
        try { localStorage.setItem(KEY, state.spacingText); } catch { /* ignore */ }
        draw();
      } });
    const reset = h('button', { type: 'button', class: 'btn btn-quiet btn-sm', text: 'Sample text', 'aria-label': 'Restore the sample text',
      onclick: () => { input.value = DEFAULT_SAMPLE; input.dispatchEvent(new Event('input')); } });
    wrap.append(h('div', { class: 'sp-head' }, h('label', { for: `${id}-in`, text: title }), reset), input,
      h('p', { class: 'help', id: `${id}-h`, text: 'Drawn with your own glyphs, their spacing and kerning. Change a setting below and it updates.' }));
  }
  wrap.append(scroller, note);
  draw();
  const off = on('preview', () => { if (!wrap.isConnected) { off(); return; } draw(); });
  return wrap;
}
