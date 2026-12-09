import test from 'node:test';
import assert from 'node:assert/strict';
import {
  PRESETS, baseName, nextMaster, validateWeights, weightStops, weightRange, tickPercent, describeWeight, previewConfig,
  groupArtifacts, weightsSummary, wantsAuto, setAutoFamily, effectiveCfg, hasMasters, testerPlan, wghtSetting, faceWeight, coverageMap, coverageOf, drawnMasters,
  describePlan, useDetectedWeight, autoPlan,
} from '../weights.js';
import { SECTIONS, findField } from '../schema.js';

const cfg = (over = {}) => ({
  names: { subfamily: '' }, style: { weight: 400, italic: false },
  masters: [{ name: 'Light', weight: 300, dir: null, grow: null }, { name: 'Bold', weight: 700, dir: '/p/Bold', grow: null }],
  instances: [], variable: { enabled: true, static_instances: true }, ...over,
});

test('presets cover thin to black', () => {
  assert.deepEqual(PRESETS.map((p) => p.weight), [100, 200, 300, 400, 500, 600, 700, 800, 900]);
  assert.equal(PRESETS[0].name, 'Thin');
  assert.equal(baseName(cfg()), 'Regular');
  assert.equal(baseName({ names: { subfamily: 'Book' }, style: { weight: 400 } }), 'Book');
  assert.equal(baseName({ names: {}, style: { weight: 700, italic: true } }), 'Bold');
  assert.equal(baseName({ names: {}, style: { weight: 600 } }), 'SemiBold', 'same rule as the core weight_name');
});

test('a new weight starts at an unused preset', () => {
  assert.deepEqual(nextMaster({ names: {}, style: { weight: 400 }, masters: [] }), { name: 'Bold', weight: 700, dir: null, grow: null });
  const m = nextMaster(cfg());
  assert.ok(![400, 300, 700].includes(m.weight), JSON.stringify(m));
});

test('valid weights pass; no masters means nothing to check', () => {
  assert.equal(validateWeights(cfg()).ok, true);
  assert.equal(validateWeights(cfg({ masters: [] })).ok, true);
});

test('weights must be whole numbers 1..1000, unique, named', () => {
  const bad = (m) => validateWeights(cfg({ masters: [m] })).masters[0];
  assert.match(bad({ name: '', weight: 300 }), /name/);
  assert.match(bad({ name: 'Light', weight: 0 }), /1 to 1000/);
  assert.match(bad({ name: 'Light', weight: 1001 }), /1 to 1000/);
  assert.match(bad({ name: 'Light', weight: 12.5 }), /whole number/);
  assert.match(bad({ name: 'Light', weight: NaN }), /whole number/);
  assert.match(bad({ name: 'Light', weight: 400 }), /already used by the base/);
  assert.match(bad({ name: 'a/b', weight: 300 }), /plain style name/);
  assert.match(bad({ name: 'Regular', weight: 300 }), /already used/);
  assert.match(bad({ name: 'Light', weight: 300, dir: '' }), /Choose the folder/);
  const dup = validateWeights(cfg({ masters: [{ name: 'A', weight: 300 }, { name: 'B', weight: 300 }] }));
  assert.equal(dup.masters[0], null);
  assert.match(dup.masters[1], /Weight 300 is already used/);
  const names = validateWeights(cfg({ masters: [{ name: 'Semi Bold', weight: 600 }, { name: 'SemiBold', weight: 700 }] }));
  assert.match(names.masters[1], /already used/);
});

test('instances sit inside the range and never repeat a style weight', () => {
  const v = (i) => validateWeights(cfg({ instances: [i] })).instances[0];
  assert.equal(v({ name: 'Medium', weight: 500 }), null);
  assert.match(v({ name: 'Heavy', weight: 900 }), /outside 300 to 700/);
  assert.match(v({ name: 'Reg', weight: 400 }), /already is a style/);
  assert.match(v({ name: 'Bold2', weight: 700 }), /already is a style/);
  assert.match(validateWeights(cfg({ masters: [], instances: [{ name: 'M', weight: 500 }] })).instances[0], /extra weight first/);
});

test('turning both outputs off is an error for a multi-weight project', () => {
  const r = validateWeights(cfg({ variable: { enabled: false, static_instances: false } }));
  assert.equal(r.ok, false);
  assert.match(r.general[0], /nothing is built/);
  assert.equal(validateWeights(cfg({ masters: [], variable: { enabled: false, static_instances: false } })).ok, true);
});

test('previewConfig drops unfinished rows but keeps the rest', () => {
  const c = cfg({ masters: [{ name: 'Light', weight: 300 }, { name: '', weight: 700 }, { name: 'Black', weight: NaN }] });
  const p = previewConfig(c);
  assert.deepEqual(p.masters.map((m) => m.name), ['Light']);
  assert.equal(c.masters.length, 3, 'the project itself is untouched');
  assert.equal(previewConfig(cfg({ masters: [] })).masters.length, 0);
  const none = previewConfig(cfg({ masters: [{ name: '', weight: 1 }], instances: [{ name: 'X', weight: 5 }] }));
  assert.deepEqual([none.masters.length, none.instances.length], [0, 0]);
});

test('scrubber stops and range', () => {
  const c = cfg({ instances: [{ name: 'Medium', weight: 500 }] });
  assert.deepEqual(weightStops(c).map((s) => [s.name, s.weight, s.kind]), [['Light', 300, 'synthetic'], ['Regular', 400, 'base'], ['Medium', 500, 'instance'], ['Bold', 700, 'drawn']]);
  assert.deepEqual(weightRange(c, null), [300, 700]);
  assert.deepEqual(weightRange(c, { weight_range: [250, 750] }), [250, 750], 'the backend range wins');
  assert.equal(weightRange(cfg({ masters: [] }), null), null);
  assert.deepEqual(weightStops(cfg({ masters: [] })), []);
  assert.equal(tickPercent(400, [300, 700]), 25);
  assert.equal(describeWeight(c, 300), 'Light 300 (synthesized)');
  assert.equal(describeWeight(c, 700), 'Bold 700');
  assert.equal(describeWeight(c, 450), '450, between Regular and Medium');
});

const art = (file_name, format, size, extra = {}) => ({ file_name, format, size, ...extra });
const report = (variable = true, statics = true) => ({
  weights: [{ name: 'Light', weight: 300, synthetic: true }, { name: 'Regular', weight: 400, synthetic: false }, { name: 'Bold', weight: 700, synthetic: false }],
  artifacts: [
    ...(variable ? [art('F-VF.ttf', 'ttf', 900, { variable: true }), art('F-VF.woff2', 'woff2', 400, { variable: true })] : []),
    ...(statics ? [
      art('F-Bold.ttf', 'ttf', 300, { instance: 'Bold', weight: 700 }), art('F-Light.ttf', 'ttf', 100, { instance: 'Light', weight: 300 }),
      art('F-Light.woff2', 'woff2', 50, { instance: 'Light', weight: 300 }), art('F-Regular.ttf', 'ttf', 200, { instance: 'Regular', weight: 400 }),
    ] : []),
    art('F.css', null, 10), art('myfonty.json', null, 5),
  ],
});

test('build files are grouped: variable first, instances by weight, the rest last', () => {
  const g = groupArtifacts(report());
  assert.equal(g.multi, true);
  assert.deepEqual(g.variable.map((a) => a.file_name), ['F-VF.ttf', 'F-VF.woff2']);
  assert.deepEqual(g.instances.map((i) => [i.name, i.weight, i.files.length]), [['Light', 300, 2], ['Regular', 400, 1], ['Bold', 700, 1]]);
  assert.deepEqual(g.other.map((a) => a.file_name), ['F.css', 'myfonty.json']);
  assert.equal(g.variableBytes, 1300);
  assert.equal(g.instanceBytes, 650);
  assert.equal(weightsSummary(report()), 'variable font and 3 static styles');
  assert.equal(weightsSummary(report(true, false)), 'variable font');
  assert.equal(groupArtifacts({ artifacts: [art('a.ttf', 'ttf', 1), art('a.css', null, 1)] }).multi, false);
  assert.equal(weightsSummary({ artifacts: [art('a.ttf', 'ttf', 1)] }), '');
});

test('tester: a variable build gets one weight slider over the built range', () => {
  const p = testerPlan(report());
  assert.equal(p.mode, 'variable');
  assert.deepEqual(p.files.map((a) => a.file_name), ['F-VF.ttf', 'F-VF.woff2'], 'TTF is preferred, static files are not offered');
  assert.deepEqual(p.range, [300, 700]);
  assert.equal(wghtSetting(412.4), '"wght" 412');
  assert.equal(faceWeight(p.range), '300 700');
});

test('tester: static instances only give a style choice, a plain build stays plain', () => {
  const p = testerPlan(report(false, true));
  assert.equal(p.mode, 'instances');
  assert.deepEqual(p.instances.map((i) => i.name), ['Light', 'Regular', 'Bold']);
  assert.deepEqual(p.instances[0].files.map((a) => a.file_name), ['F-Light.ttf', 'F-Light.woff2']);
  const s = testerPlan({ artifacts: [art('F.woff2', 'woff2', 1), art('F.ttf', 'ttf', 2), art('F.css', null, 1), art('F.eot', 'eot', 1)] });
  assert.equal(s.mode, 'single');
  assert.deepEqual(s.files.map((a) => a.file_name), ['F.ttf', 'F.woff2']);
  assert.equal(testerPlan(undefined).mode, 'single');
});

test('coverage comes from the folder scan and MF071-MF073', () => {
  const masters = [
    { name: 'Regular', base: true, synthetic: false, missing: [] },
    { name: 'Light', base: false, synthetic: true, missing: [] },
    { name: 'Bold', base: false, synthetic: false, missing: ['q'] },
    { name: 'Extra Bold', base: false, synthetic: false, missing: [] },
  ];
  const diags = [
    { code: 'MF071', message: 'master `Bold` has no drawing for `g`', glyph: 'g' },
    { code: 'MF072', message: 'master `Extra Bold`: `B` is held flat', file: '/p/XB/B.svg' },
    { code: 'MF073', message: 'master `Bold`: `S` repaired', glyph: 'S' },
    { code: 'MF073', message: 'master `Bold`: `g` repaired', glyph: 'g' },
    { code: 'MF010', message: 'unrelated', glyph: 'g' },
    { code: 'MF071', message: 'master `Nope` is not ours', glyph: 'z' },
  ];
  const map = coverageMap(diags, masters);
  assert.deepEqual(coverageOf(map, 'g'), [['Bold', 'missing']], 'the worst state wins');
  assert.deepEqual(coverageOf(map, 'B'), [['Extra Bold', 'flat']], 'matched by the file stem; the longer master name wins');
  assert.deepEqual(coverageOf(map, 'S'), [['Bold', 'repaired']]);
  assert.deepEqual(coverageOf(map, 'q'), [['Bold', 'missing']], 'a stem missing from the folder scan');
  assert.deepEqual(coverageOf(map, 'z'), []);
  assert.deepEqual(drawnMasters(masters).map((m) => m.name), ['Bold', 'Extra Bold']);
});

test('the Weights section exists and its fields are the model keys', () => {
  const s = SECTIONS.find((x) => x.id === 'weights');
  assert.ok(s && s.custom === 'weights');
  for (const p of ['variable.enabled', 'variable.static_instances', 'synthesis.strength', 'synthesis.contrast', 'synthesis.corners', 'synthesis.miter_limit', 'synthesis.keep_heights', 'synthesis.respace']) {
    assert.ok(findField(p), p);
    assert.ok(findField(p).help, `${p} has plain-language help`);
  }
  assert.deepEqual(findField('synthesis.corners').options.map((o) => o.value), ['miter', 'round', 'bevel']);
  assert.equal(findField('synthesis.strength').min, 0.1);
  assert.equal(findField('synthesis.miter_limit').max, 20);
  assert.equal(findField('synthesis.contrast').type, 'opt-number');
});

test('automatic weights: nothing until the backend answers, then the listed family', () => {
  const c = cfg({ masters: [], instances: [], style: { weight: 600, italic: false }, synthesis: { auto_weights: true } });
  assert.equal(wantsAuto(c), true);
  assert.equal(hasMasters(c), false, 'unknown family: show nothing rather than guess');
  const fam = { masters: [{ name: 'Light', weight: 300, dir: null, grow: null }, { name: 'Black', weight: 900, dir: null, grow: null }], instances: [{ name: 'Bold', weight: 700 }] };
  setAutoFamily(c, fam);
  assert.equal(hasMasters(c), true);
  assert.deepEqual(weightStops(c).map((s) => s.weight), [300, 600, 700, 900]);
  assert.deepEqual(weightRange(c, null), [300, 900]);
  // a different base weight invalidates the answer
  assert.equal(hasMasters({ ...c, style: { weight: 400 } }), false);
  // listed masters win over automatic ones
  assert.equal(wantsAuto({ ...c, masters: [{ name: 'X', weight: 800 }] }), false);
  assert.equal(effectiveCfg({ ...c, synthesis: { auto_weights: false } }).masters.length, 0);
});

// ---- weight plan (the core measures, the UI words it) ------------------------------------------------

const plan = (over = {}) => ({
  method: 'letters', stem_percent: 18.7, reference: 'cap height', detected_weight: 600, detected_name: 'SemiBold',
  declared_weight: 400, declared_name: 'Regular', disagrees: true, base_weight: 600, base_name: 'SemiBold',
  masters: [{ name: 'Black', weight: 900, dir: null, grow: null }], instances: [{ name: 'Bold', weight: 700 }],
  dropped: [{ weight: 300, name: 'Light', reason: 'it needs -32.6 units per side' }], ...over,
});

test('describePlan words the detected weight, the disagreement and what is made or dropped', () => {
  const d = describePlan(plan());
  assert.equal(d.detected, 'Detected: SemiBold (stem 18.7% of cap height)');
  assert.match(d.warning, /declared Regular 400.*measures SemiBold 600/);
  assert.equal(d.canUseDetected, true);
  assert.deepEqual(d.made, ['SemiBold 600 (your drawing)', 'Bold 700 (interpolated)', 'Black 900 (synthesized)']);
  assert.deepEqual(d.dropped.map((x) => x.weight), [300]);
});

test('describePlan stays quiet when the declaration agrees, and is honest when nothing could be measured', () => {
  const ok = describePlan(plan({ disagrees: false, declared_weight: 600, declared_name: 'SemiBold' }));
  assert.equal(ok.warning, null);
  assert.equal(ok.canUseDetected, false);
  const unknown = describePlan(plan({ method: 'unknown', detected_weight: null, masters: [], instances: [], dropped: [] }));
  assert.match(unknown.unknown, /could not be measured.*no other weights/);
  assert.equal(unknown.detected, null);
  const strokes = describePlan(plan({ method: 'strokes', disagrees: false }));
  assert.match(strokes.detected, /not to tell which weight/);
  assert.deepEqual(describePlan(null).made, []);
});

test('useDetectedWeight returns a new project with the detected base weight and no listed weights', () => {
  const c = cfg();
  const next = useDetectedWeight(c, plan());
  assert.equal(next.style.weight, 600);
  assert.deepEqual([next.masters, next.instances], [[], []]);
  assert.equal(c.style.weight, 400, 'the input is untouched');
  assert.equal(useDetectedWeight(c, plan({ detected_weight: null })), c);
});

test('the automatic family is keyed by what the plan depends on and carries the plan', () => {
  const c = cfg({ masters: [], synthesis: { auto_weights: true, detect_weight: false } });
  setAutoFamily(c, { masters: [], instances: [], plan: plan() });
  assert.equal(autoPlan(c).detected_weight, 600);
  c.synthesis.detect_weight = true;
  assert.equal(autoPlan(c), null, 'turning detection on invalidates the old answer');
});
