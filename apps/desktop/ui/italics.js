// Helpers of the italic companion: client-side checks, the preview configuration, the coverage
// readout and where a previewed glyph came from. Pure (no DOM), so `node --test ui/tests` can check
// them. The numbers (default angle, range) come from the backend (`italic_defaults`, myfonty-core);
// the values below are only what is used until it has answered. The backend repeats every check.

/** What is used until `italic_defaults` has answered; the same numbers as the core. */
export const FALLBACK_DEFAULTS = { angle: 12, min_angle: -30, max_angle: 30 };

export const italicOn = (cfg) => !!cfg?.italic?.enabled;

const norm = (p) => String(p ?? '').trim().replace(/[\\/]+$/, '');

/**
 * Messages (`null` = fine) for the italic settings:
 *  - `conflict`: the base font is already marked italic (Style, Italic), which cannot be combined;
 *  - `angle`: outside the range the core accepts;
 *  - `dir`: an empty folder, or the folder of the upright / of a weight.
 */
export function validateItalic(cfg, defaults = FALLBACK_DEFAULTS) {
  const out = { conflict: null, angle: null, dir: null, ok: true };
  const it = cfg?.italic;
  if (!it?.enabled) return out;
  if (cfg.style?.italic) out.conflict = 'The base font is marked italic under Style. An italic companion needs an upright base: turn the Style option off, or turn the italic companion off.';
  const a = Number(it.angle);
  if (!Number.isFinite(a) || a < defaults.min_angle || a > defaults.max_angle) out.angle = `The angle must be a number from ${defaults.min_angle} to ${defaults.max_angle} degrees.`;
  if (it.dir != null) {
    const d = norm(it.dir);
    const used = [cfg.input?.dir, ...(cfg.masters ?? []).map((m) => m.dir)].filter((x) => x != null).map(norm);
    if (!d) out.dir = 'Choose the folder, or clear it to synthesize every glyph.';
    else if (used.includes(d)) out.dir = 'This folder is already used for a weight. The drawn italic glyphs need a folder of their own.';
  }
  out.ok = !out.conflict && !out.angle && !out.dir;
  return out;
}

/** The first message of [`validateItalic`], for a toast. */
export const firstProblem = (v) => v.conflict ?? v.angle ?? v.dir ?? null;

/**
 * The settings as the preview should see them: while the italic settings are being edited (a blank
 * folder, an angle half typed) the glyphs stay visible. A project the core would refuse (an italic
 * base font) previews as the upright only.
 */
export function italicPreviewConfig(cfg, defaults = FALLBACK_DEFAULTS) {
  if (!italicOn(cfg)) return cfg;
  const v = validateItalic(cfg, defaults);
  if (v.ok) return cfg;
  const c = structuredClone(cfg);
  if (v.conflict) { c.italic.enabled = false; return c; }
  if (v.angle) c.italic.angle = defaults.angle;
  if (v.dir) c.italic.dir = null;
  return c;
}

/** Does the preview show the italic half of the family? Needs the companion and the user's choice. */
export const showingItalic = (cfg, wanted) => italicOn(cfg) && !!wanted;

/** The coverage of the italic folder (`scan.italic`) in words and numbers. */
export function coverage(s) {
  if (!s) return null;
  const total = s.total ?? s.drawn + s.synthesized;
  const text = !s.dir
    ? `All ${total} glyphs are synthesized from the upright.`
    : `${s.drawn} drawn / ${s.synthesized} synthesized, of ${total} glyphs.`;
  return { drawn: s.drawn, synthesized: s.synthesized, total, hasFolder: !!s.dir, files: s.files ?? 0, fallback: s.fallback ?? [], extra: s.extra ?? [], text };
}

/** At most `max` names, and how many were left out. */
export function shortList(list, max = 14) {
  const shown = (list ?? []).slice(0, max);
  return { shown, more: Math.max(0, (list ?? []).length - shown.length) };
}

/** Where a previewed italic glyph came from: `drawn`, `synthesized`, or null (no italic preview / generated). */
export function italicOrigin(preview, name) {
  const info = preview?.italic_info;
  if (!preview?.italic || !info) return null;
  if (info.drawn?.includes(name)) return 'drawn';
  if (info.synthesized?.includes(name)) return 'synthesized';
  return null;
}

/** What the lean detection found, for the button's caption (core wrote `note`; this only adds the numbers). */
export function leanSummary(d) {
  if (!d) return '';
  const fmt = (v) => (v == null ? 'none found' : `${Math.round(v * 10) / 10}°`);
  return `${d.note} (upright ${fmt(d.upright)}, drawn italic ${fmt(d.drawn)}; suggested ${d.suggested}°)`;
}

/** The sentence for a build report's italic part ("Italic: 12° lean, 16 drawn, 3 synthesized"), or ''. */
export function italicBuildLine(report) {
  const i = report?.italic;
  if (!i) return '';
  const parts = [`${i.angle}° lean`];
  if (i.drawn) parts.push(`${i.drawn} glyph${i.drawn === 1 ? '' : 's'} drawn`);
  parts.push(`${i.synthesized} synthesized`);
  return `Italic: ${parts.join(', ')}`;
}
