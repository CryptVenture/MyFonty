// Pure helpers for the spacing strip and the kerning table (no DOM; unit tested).

export const DEFAULT_SAMPLE = 'HAMBURGEFONTS AVATAR Typography 0123';

/** Key for a kerning pair in a Map (glyph names never contain NUL). */
const pairKey = (l, r) => `${l}\u0000${r}`;

/**
 * Lays `text` out with the preview's glyphs.
 * Each character maps to a glyph by codepoint; kerning (glyph names, font units) shifts the right
 * glyph of a pair. A character without a glyph draws nothing and advances by the space glyph, or a
 * quarter em. Returns `{ items, width, em, ascent, descent }`; items are `{ ch, name, x, advance, d }`.
 */
export function layoutText(text, pv) {
  const em = pv?.units_per_em || 1000;
  const glyphs = pv?.glyphs ?? [];
  const byCp = new Map();
  for (const g of glyphs) for (const cp of g.codepoints ?? []) if (!byCp.has(cp)) byCp.set(cp, g);
  const kern = new Map();
  for (const k of pv?.kerning ?? []) kern.set(pairKey(k.left, k.right), k.value);
  const spaceAdv = byCp.get(0x20)?.advance ?? em / 4;
  const items = [];
  let x = 0;
  let prev = null;
  for (const ch of Array.from(String(text ?? ''))) {
    const g = byCp.get(ch.codePointAt(0)) ?? null;
    if (g && prev) x += kern.get(pairKey(prev, g.name)) ?? 0;
    const advance = g ? g.advance : spaceAdv;
    items.push({ ch, name: g?.name ?? null, x, advance, d: g?.path_d ?? '' });
    x += advance;
    prev = g ? g.name : null;
  }
  return { items, width: x, em, ascent: pv?.ascent ?? em * 0.8, descent: pv?.descent ?? em * 0.2 };
}

/** Rows for the kerning table: filter by `query` (case-insensitive substring of either name or the
 *  value), then sort by `key` (`left` | `right` | `value`) in `dir` (1 or -1). Does not mutate. */
export function filterSortPairs(pairs, { query = '', key = 'left', dir = 1 } = {}) {
  const q = String(query).trim().toLowerCase();
  const rows = q
    ? pairs.filter((p) => p.left.toLowerCase().includes(q) || p.right.toLowerCase().includes(q) || String(p.value) === q)
    : [...pairs];
  const cmp = key === 'value'
    ? (a, b) => a.value - b.value
    : (a, b) => a[key].localeCompare(b[key], 'en', { numeric: true });
  // Ties fall back to the other columns so the order is stable and predictable.
  return rows.sort((a, b) => dir * cmp(a, b) || a.left.localeCompare(b.left) || a.right.localeCompare(b.right));
}

/** Adds or replaces a manual pair (same left and right) in a copy of `list`. */
export function upsertPair(list, pair) {
  const out = list.filter((p) => !(p.left === pair.left && p.right === pair.right));
  out.push(pair);
  return out;
}
