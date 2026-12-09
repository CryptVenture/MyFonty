import test from 'node:test';
import assert from 'node:assert/strict';
import {
  FALLBACK_DEFAULTS, italicOn, validateItalic, firstProblem, italicPreviewConfig, showingItalic, coverage, shortList,
  italicOrigin, leanSummary, italicBuildLine,
} from '../italics.js';
import { groupArtifacts, weightsSummary, testerPlan } from '../weights.js';
import { installContents, installContentsText } from '../install.js';
import { SECTIONS, findField } from '../schema.js';

const cfg = (italic = {}, over = {}) => ({
  input: { dir: '/p/Regular' }, style: { weight: 400, italic: false },
  masters: [{ name: 'Bold', weight: 700, dir: '/p/Bold' }],
  ...over,
  italic: { enabled: true, angle: 12, dir: null, compensate: true, ...italic },
});

test('italic is only checked when it is on', () => {
  assert.equal(italicOn(cfg()), true);
  assert.equal(italicOn(cfg({ enabled: false })), false);
  assert.equal(italicOn(undefined), false);
  const off = cfg({ enabled: false, angle: 99, dir: '' }, { style: { italic: true } });
  assert.deepEqual(validateItalic(off), { conflict: null, angle: null, dir: null, ok: true });
  assert.equal(validateItalic(cfg()).ok, true);
});

test('angle: 0 and negative angles are fine, outside the core range is not', () => {
  for (const a of [0, -30, 30, 12.5, -8]) assert.equal(validateItalic(cfg({ angle: a })).angle, null, String(a));
  for (const a of [31, -30.5, NaN, 'x']) assert.match(validateItalic(cfg({ angle: a })).angle, /from -30 to 30/, String(a));
  // the bounds come from the backend when it has answered
  assert.equal(validateItalic(cfg({ angle: 40 }), { angle: 12, min_angle: -45, max_angle: 45 }).angle, null);
  assert.deepEqual(FALLBACK_DEFAULTS, { angle: 12, min_angle: -30, max_angle: 30 }, 'the same numbers as the core');
});

test('an italic base font cannot also get a companion', () => {
  const v = validateItalic(cfg({}, { style: { weight: 400, italic: true } }));
  assert.match(v.conflict, /marked italic under Style/);
  assert.equal(v.ok, false);
  assert.equal(firstProblem(v), v.conflict);
});

test('the folder must not be empty nor one used for a weight', () => {
  assert.match(validateItalic(cfg({ dir: '  ' })).dir, /Choose the folder/);
  assert.match(validateItalic(cfg({ dir: '/p/Regular/' })).dir, /already used for a weight/);
  assert.match(validateItalic(cfg({ dir: '/p/Bold' })).dir, /already used for a weight/);
  assert.equal(validateItalic(cfg({ dir: '/p/Italic' })).dir, null);
  assert.equal(validateItalic(cfg({ dir: null })).ok, true, 'no folder: everything is synthesized');
  assert.equal(firstProblem(validateItalic(cfg())), null);
});

test('the preview keeps working while the italic settings are being edited', () => {
  const ok = cfg({ dir: '/p/Italic' });
  assert.equal(italicPreviewConfig(ok), ok, 'nothing to fix: the same object');
  const half = italicPreviewConfig(cfg({ dir: '', angle: 99 }));
  assert.equal(half.italic.dir, null);
  assert.equal(half.italic.angle, FALLBACK_DEFAULTS.angle);
  assert.equal(half.italic.enabled, true);
  const clash = cfg({}, { style: { weight: 400, italic: true } });
  const p = italicPreviewConfig(clash);
  assert.equal(p.italic.enabled, false, 'the core would refuse it: preview the upright only');
  assert.equal(clash.italic.enabled, true, 'the project itself is not touched');
  assert.equal(italicPreviewConfig(cfg({ enabled: false })).italic.enabled, false);
  assert.equal(showingItalic(cfg(), true), true);
  assert.equal(showingItalic(cfg(), false), false);
  assert.equal(showingItalic(cfg({ enabled: false }), true), false);
});

test('coverage: drawn / synthesized, the fallbacks and the ignored files', () => {
  assert.equal(coverage(undefined), null);
  const none = coverage({ dir: null, drawn: 0, synthesized: 52, total: 52, files: 0, fallback: [], extra: [] });
  assert.match(none.text, /All 52 glyphs are synthesized/);
  assert.equal(none.hasFolder, false);
  const c = coverage({ dir: '/p/Italic', drawn: 40, synthesized: 12, total: 52, files: 41, fallback: ['a', 'b'], extra: ['Z'] });
  assert.equal(c.text, '40 drawn / 12 synthesized, of 52 glyphs.');
  assert.deepEqual([c.drawn, c.synthesized, c.fallback, c.extra], [40, 12, ['a', 'b'], ['Z']]);
  assert.deepEqual(shortList(['a', 'b', 'c'], 2), { shown: ['a', 'b'], more: 1 });
  assert.deepEqual(shortList(undefined), { shown: [], more: 0 });
});

test('where a previewed italic glyph came from', () => {
  const pv = { italic: true, italic_info: { angle: 12, drawn: ['A'], synthesized: ['B'] } };
  assert.equal(italicOrigin(pv, 'A'), 'drawn');
  assert.equal(italicOrigin(pv, 'B'), 'synthesized');
  assert.equal(italicOrigin(pv, 'space'), null);
  assert.equal(italicOrigin({ ...pv, italic: false }, 'A'), null, 'the upright preview has no origin');
  assert.equal(italicOrigin(undefined, 'A'), null);
});

test('lean detection and the build line are worded from the backend numbers', () => {
  const d = { upright: 15.04, drawn: null, suggested: 0, note: 'the upright glyphs already lean about 15.0 degrees' };
  assert.match(leanSummary(d), /already lean about 15.0 degrees \(upright 15°, drawn italic none found; suggested 0°\)/);
  assert.equal(leanSummary(null), '');
  assert.equal(italicBuildLine({ italic: { angle: 12, drawn: 16, synthesized: 3 } }), 'Italic: 12° lean, 16 glyphs drawn, 3 synthesized');
  assert.equal(italicBuildLine({ italic: { angle: -8, drawn: 0, synthesized: 52 } }), 'Italic: -8° lean, 52 synthesized');
  assert.equal(italicBuildLine({ italic: { angle: 12, drawn: 1, synthesized: 0 } }), 'Italic: 12° lean, 1 glyph drawn, 0 synthesized');
  assert.equal(italicBuildLine({}), '');
});

// ---- the Build view and the tester group italic files with their weights ------------------------------

const art = (file_name, format, extra = {}) => ({ file_name, format, size: 100, ...extra });
const family = () => ({
  weights: [{ name: 'Regular', weight: 400 }, { name: 'Bold', weight: 700 }],
  artifacts: [
    art('F-VF.ttf', 'ttf', { variable: true }), art('F-Italic-VF.ttf', 'ttf', { variable: true, italic: true }),
    art('F-Regular.ttf', 'ttf', { instance: 'Regular', weight: 400 }), art('F-Italic.ttf', 'ttf', { instance: 'Regular', weight: 400, italic: true }),
    art('F-Bold.ttf', 'ttf', { instance: 'Bold', weight: 700 }), art('F-BoldItalic.ttf', 'ttf', { instance: 'Bold', weight: 700, italic: true }),
    art('F-BoldItalic.woff2', 'woff2', { instance: 'Bold', weight: 700, italic: true }),
    art('F.css', null),
  ],
});

test('the build groups an italic file with its upright weight, upright first', () => {
  const g = groupArtifacts(family());
  assert.equal(g.hasItalic, true);
  assert.deepEqual(g.variable.map((a) => a.file_name), ['F-VF.ttf', 'F-Italic-VF.ttf']);
  assert.deepEqual(g.instances.map((i) => [i.name, i.weight, i.files.map((a) => a.file_name)]), [
    ['Regular', 400, ['F-Regular.ttf', 'F-Italic.ttf']],
    ['Bold', 700, ['F-Bold.ttf', 'F-BoldItalic.ttf', 'F-BoldItalic.woff2']],
  ]);
  assert.deepEqual(g.other.map((a) => a.file_name), ['F.css']);
  assert.equal(weightsSummary(family()), 'variable font and 2 static styles, each with an italic');
  const plain = family();
  plain.artifacts = plain.artifacts.filter((a) => !a.italic);
  assert.equal(groupArtifacts(plain).hasItalic, false);
  assert.equal(weightsSummary(plain), 'variable font and 2 static styles');
});

test('the tester offers the italic of a variable font, of static styles and of a single style', () => {
  const v = testerPlan(family());
  assert.equal(v.mode, 'variable');
  assert.equal(v.hasItalic, true);
  assert.deepEqual(v.files.map((a) => a.file_name), ['F-VF.ttf']);
  assert.deepEqual(v.italicFiles.map((a) => a.file_name), ['F-Italic-VF.ttf']);

  const noVf = { ...family(), artifacts: family().artifacts.filter((a) => !a.variable) };
  const s = testerPlan(noVf);
  assert.equal(s.mode, 'instances');
  assert.equal(s.hasItalic, true);
  assert.deepEqual(s.instances.map((i) => [i.name, i.files.map((a) => a.file_name), i.italicFiles.map((a) => a.file_name)]), [
    ['Regular', ['F-Regular.ttf'], ['F-Italic.ttf']],
    ['Bold', ['F-Bold.ttf'], ['F-BoldItalic.ttf', 'F-BoldItalic.woff2']],
  ]);

  const one = testerPlan({ artifacts: [art('G.ttf', 'ttf'), art('G-Italic.ttf', 'ttf', { italic: true }), art('G-Italic.woff2', 'woff2', { italic: true })] });
  assert.equal(one.mode, 'single');
  assert.deepEqual(one.files.map((a) => a.file_name), ['G.ttf']);
  assert.deepEqual(one.italicFiles.map((a) => a.file_name), ['G-Italic.ttf', 'G-Italic.woff2']);
  assert.equal(testerPlan({ artifacts: [art('G.ttf', 'ttf')] }).hasItalic, false);
});

test('install counts the italic styles apart, one font per style', () => {
  const r = family();
  assert.deepEqual(installContents(r, null, false), { total: 4, italic: 2, upright: 2 });
  assert.deepEqual(installContents(r, null, true), { total: 2, italic: 1, upright: 1 }, 'the two variable fonts');
  assert.deepEqual(installContents(r, 'otf', false), { total: 0, italic: 0, upright: 0 });
  assert.equal(installContentsText(installContents(r, null, false)), '4 fonts: 2 upright and 2 italic');
  const upright = { artifacts: r.artifacts.filter((a) => !a.italic) };
  assert.equal(installContentsText(installContents(upright, null, false)), '', 'nothing to point out without an italic');
});

// ---- the settings form ---------------------------------------------------------------------------------

test('the Italics section is generated from the schema with the model keys', () => {
  const sec = SECTIONS.find((s) => s.id === 'italics');
  assert.ok(sec, 'Italics section');
  assert.equal(sec.custom, 'italics');
  const paths = sec.groups.flatMap((g) => g.fields.map((f) => f.path));
  assert.deepEqual(paths, ['italic.enabled', 'italic.angle', 'italic.compensate']);
  const angle = findField('italic.angle');
  assert.equal(angle.type, 'slider');
  assert.deepEqual([angle.min, angle.max], [FALLBACK_DEFAULTS.min_angle, FALLBACK_DEFAULTS.max_angle]);
  assert.equal(angle.unit, '°');
  // the existing option is clearly the other thing
  assert.match(findField('style.italic').label, /itself italic/);
  assert.match(findField('style.italic').help, /Italics section/);
  // the section sits right after the weights
  const ids = SECTIONS.map((s) => s.id);
  assert.equal(ids.indexOf('italics'), ids.indexOf('weights') + 1);
});
