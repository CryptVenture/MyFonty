import test from 'node:test';
import assert from 'node:assert/strict';
import { layoutText, filterSortPairs, upsertPair } from '../spacinglayout.js';

const pv = {
  units_per_em: 1000, ascent: 800, descent: 200,
  glyphs: [
    { name: 'space', codepoints: [32], advance: 300, path_d: '' },
    { name: 'A', codepoints: [65], advance: 600, path_d: 'M0 0' },
    { name: 'V', codepoints: [86], advance: 620, path_d: 'M1 1' },
  ],
  kerning: [{ left: 'A', right: 'V', value: -80 }],
};

test('places glyphs at the running advance', () => {
  const l = layoutText('AA', pv);
  assert.deepEqual(l.items.map((i) => i.x), [0, 600]);
  assert.equal(l.width, 1200);
});

test('applies kerning to the right glyph of a pair', () => {
  const l = layoutText('AVA', pv);
  assert.equal(l.items[1].x, 520);
  assert.equal(l.items[2].x, 520 + 620);
  assert.equal(l.width, 520 + 620 + 600);
});

test('a missing character advances by the space glyph and breaks kerning', () => {
  const l = layoutText('A?V', pv);
  assert.equal(l.items[1].name, null);
  assert.equal(l.items[1].d, '');
  assert.equal(l.items[1].advance, 300);
  assert.equal(l.items[2].x, 900);
});

test('falls back to a quarter em without a space glyph, and handles empty input', () => {
  const l = layoutText('?', { ...pv, glyphs: [] });
  assert.equal(l.width, 250);
  assert.deepEqual(layoutText('', pv).items, []);
  assert.equal(layoutText(null, null).width, 0);
});

test('astral characters count once', () => {
  assert.equal(layoutText('\u{1F600}A', pv).items.length, 2);
});

const pairs = [
  { left: 'T', right: 'o', value: -90 },
  { left: 'A', right: 'V', value: -60 },
  { left: 'A', right: 'T', value: -40 },
];

test('filters by name or exact value', () => {
  assert.equal(filterSortPairs(pairs, { query: 'v' }).length, 1);
  assert.equal(filterSortPairs(pairs, { query: 'a' }).length, 2);
  assert.equal(filterSortPairs(pairs, { query: '-40' })[0].right, 'T');
});

test('sorts by column and direction without mutating', () => {
  assert.deepEqual(filterSortPairs(pairs, { key: 'value', dir: 1 }).map((p) => p.value), [-90, -60, -40]);
  assert.deepEqual(filterSortPairs(pairs, { key: 'value', dir: -1 }).map((p) => p.value), [-40, -60, -90]);
  assert.deepEqual(filterSortPairs(pairs, { key: 'left' }).map((p) => p.right), ['T', 'V', 'o']);
  assert.equal(pairs[0].left, 'T');
});

test('upsert replaces the same pair', () => {
  const out = upsertPair([{ left: 'A', right: 'V', value: -10 }], { left: 'A', right: 'V', value: -50 });
  assert.deepEqual(out, [{ left: 'A', right: 'V', value: -50 }]);
});
