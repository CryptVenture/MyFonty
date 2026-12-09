// Draws a glyph inside its metric guide lines. Preview path data is already y-flipped (y-down,
// baseline at y = 0), so the viewBox is `x -ascent width (ascent + descent)`.
import { esc, safePath } from './ui.js';

export function metricsOf(pv) {
  return { em: pv.units_per_em, asc: pv.ascent, desc: pv.descent, cap: pv.cap_height, xh: pv.x_height };
}

export const GUIDES = [
  { id: 'ascent', label: 'Ascent', cls: 'g-edge', y: (m) => -m.asc, value: (m) => m.asc },
  { id: 'cap', label: 'Cap height', cls: 'g-cap', y: (m) => -m.cap, value: (m) => m.cap },
  { id: 'xh', label: 'x-height', cls: 'g-xh', y: (m) => -m.xh, value: (m) => m.xh },
  { id: 'base', label: 'Baseline', cls: 'g-base', y: () => 0, value: () => 0 },
  { id: 'desc', label: 'Descent', cls: 'g-edge', y: (m) => m.desc, value: (m) => -m.desc },
];

/**
 * @param {object} pv  Preview
 * @param {object} g   GlyphPreview (or a stub with empty path_d)
 * @param {{detail?: boolean, ink?: string}} o
 */
export function glyphSvg(pv, g, { detail = false } = {}) {
  const m = metricsOf(pv);
  const adv = Math.max(g.advance || 0, m.em * 0.2);
  const pad = m.em * (detail ? 0.12 : 0.08);
  const x0 = -pad;
  const w = adv + pad * 2;
  const h = m.asc + m.desc;
  const line = (gd) => {
    if (!gd.value(m) && gd.id !== 'base') return '';
    return `<line class="${gd.cls}" x1="${x0}" x2="${x0 + w}" y1="${gd.y(m)}" y2="${gd.y(m)}"/>`;
  };
  const guides = (detail ? GUIDES : GUIDES.filter((x) => ['cap', 'xh', 'base'].includes(x.id))).map(line).join('');
  const edges = detail ? `<line class="g-adv" x1="0" x2="0" y1="${-m.asc}" y2="${m.desc}"/><line class="g-adv" x1="${adv}" x2="${adv}" y1="${-m.asc}" y2="${m.desc}"/>` : '';
  // Side bearings: the advance box is tinted, the two bearings more strongly (detail only).
  const hasInk = detail && g.path_d && g.lsb != null && g.rsb != null;
  const lsb = hasInk ? Math.max(0, Math.min(g.lsb, adv)) : 0;
  const rsb = hasInk ? Math.max(0, Math.min(g.rsb, adv - lsb)) : 0;
  const box = detail ? `<rect class="g-box" x="0" y="${-m.asc}" width="${adv}" height="${h}"/>` : '';
  const bearings = hasInk
    ? `<rect class="g-sb" x="0" y="${-m.asc}" width="${lsb}" height="${h}"/><rect class="g-sb" x="${adv - rsb}" y="${-m.asc}" width="${rsb}" height="${h}"/>`
    : '';
  const d = safePath(g.path_d);
  const ink = d ? `<path class="g-ink" d="${esc(d)}"/>` : '';
  return `<svg class="${detail ? 'art art-detail' : 'art'}" viewBox="${x0} ${-m.asc} ${w} ${h}" preserveAspectRatio="xMidYMid meet" role="img" aria-label="${esc(g.name)}" focusable="false">${box}${bearings}${guides}${edges}${ink}</svg>`;
}
