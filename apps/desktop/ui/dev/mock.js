// Browser-only stand-in for the Tauri backend, so ui/index.html can be opened in any browser
// (`python3 -m http.server -d apps/desktop/ui`) to check layout. Never loaded inside the app.
const listeners = new Map();
const emit = (event, payload) => (listeners.get(event) ?? []).forEach((cb) => cb({ event, payload }));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const DEFAULTS = {
  format_version: 1,
  input: { dir: '', recursive: false, prefer: 'error', pua: false },
  names: { family: 'MyFont', subfamily: '', full_name: null, postscript_name: null, version: '1.000', copyright: '', trademark: '', license: '', license_url: '', description: '', designer: '', designer_url: '', manufacturer: '', vendor_url: '', vendor_id: 'NONE' },
  style: { weight: 400, width: 5, italic: false, italic_angle: 0 },
  metrics: { units_per_em: 1000, ascent: 800, descent: 200, line_gap: 0, cap_height: 700, scale: 'auto', vertical: 'auto', horizontal: 'auto', frame_baseline: 0.8, side_bearing: 50, space_width: null, tolerance: 0.5 },
  features: { ligatures: true, alternates: true },
  output: { dir: 'dist', basename: null, formats: ['ttf', 'otf', 'woff', 'woff2'], timestamp: null, bump_version: 'none' },
  web: { css: true, specimen: true, font_display: 'swap', url_prefix: '', unicode_range: false },
  spacing: { mode: 'auto', looseness: 1.0, depth: 15, tracking: 0, kerning: 'auto', kern_threshold: 6, kern_limit: 300 },
  kerning: [],
  masters: [],
  instances: [],
  variable: { enabled: true, static_instances: true },
  synthesis: { strength: 1.0, contrast: null, corners: 'miter', miter_limit: 4.0, keep_heights: true, respace: true, auto_weights: false },
  italic: { enabled: false, angle: 12, dir: null, compensate: true },
  package: { enabled: false, name: null, license: 'auto', license_file: null, readme: true, checksums: true, extra: [] },
  glyphs: {},
  strict: false,
  ignore: [],
};

const MOCK_LICENSES = [
  { id: 'ofl', label: 'SIL Open Font License 1.1 (the usual choice for free fonts)', spdx: 'OFL-1.1', license: 'This Font Software is licensed under the SIL Open Font License, Version 1.1. This license is available with a FAQ at: https://openfontlicense.org', license_url: 'https://openfontlicense.org', choice: 'ofl', recommended: true, packaged_text: true, note: '' },
  { id: 'apache-2.0', label: 'Apache License 2.0', spdx: 'Apache-2.0', license: 'Licensed under the Apache License, Version 2.0. You may obtain a copy of the License at https://www.apache.org/licenses/LICENSE-2.0', license_url: 'https://www.apache.org/licenses/LICENSE-2.0', choice: 'apache2', recommended: false, packaged_text: true, note: '' },
  { id: 'mit', label: 'MIT License', spdx: 'MIT', license: 'Licensed under the MIT License. https://opensource.org/license/mit', license_url: 'https://opensource.org/license/mit', choice: 'mit', recommended: false, packaged_text: true, note: '' },
  { id: 'cc0', label: 'CC0 1.0 / public domain', spdx: 'CC0-1.0', license: 'To the extent possible under law, the designer has waived all copyright and related or neighboring rights to this font (CC0 1.0 Universal Public Domain Dedication).', license_url: 'https://creativecommons.org/publicdomain/zero/1.0/', choice: 'cc0', recommended: false, packaged_text: true, note: '' },
  { id: 'cc-by-4.0', label: 'Creative Commons Attribution 4.0 (CC BY 4.0)', spdx: 'CC-BY-4.0', license: 'This font is licensed under the Creative Commons Attribution 4.0 International License (CC BY 4.0).', license_url: 'https://creativecommons.org/licenses/by/4.0/', choice: null, recommended: false, packaged_text: true, note: '' },
  { id: 'proprietary', label: 'All rights reserved / proprietary / commercial (custom terms)', spdx: null, license: 'All rights reserved. This font is proprietary; using it requires a licence from the copyright holder.', license_url: '', choice: null, recommended: false, packaged_text: true, note: '' },
  { id: 'custom', label: 'Custom (write my own text)', spdx: null, license: '', license_url: '', choice: null, recommended: false, packaged_text: false, note: '' },
];

const stems = [];
for (let c = 0x41; c <= 0x5a; c++) stems.push('U+' + c.toString(16).toUpperCase().padStart(4, '0'));
for (let c = 0x61; c <= 0x7a; c++) stems.push('U+' + c.toString(16).toUpperCase().padStart(4, '0'));
for (const d of '0123456789') stems.push(d);
stems.push('f_i', 'g.alt', 'logo');

const cpOf = (stem) => (stem.startsWith('U+') ? parseInt(stem.slice(2), 16) : stem.length === 1 ? stem.codePointAt(0) : null);
// `SHEAR` (tan of the italic angle) is set while an italic preview is drawn: shapes become polygons leaning right.
let SHEAR = 0;
const lean = (x, y) => Math.round((x + (-y - 250) * SHEAR) * 10) / 10;
const poly = (pts) => `M${pts.map(([x, y]) => `${lean(x, y)} ${y}`).join('L')}Z`;
const rect = (x, y, w, h) => (SHEAR ? poly([[x, y], [x + w, y], [x + w, y + h], [x, y + h]]) : `M${x} ${y}h${w}v${h}h${-w}Z`);
const oval = (cx, cy, rx, ry, rev) => {
  if (SHEAR) {
    const pts = Array.from({ length: 28 }, (_, i) => { const t = ((rev ? -1 : 1) * i * 2 * Math.PI) / 28; return [cx + rx * Math.cos(t), cy + ry * Math.sin(t)]; });
    return poly(pts);
  }
  return `M${cx - rx} ${cy}a${rx} ${ry} 0 1 ${rev ? 1 : 0} ${2 * rx} 0a${rx} ${ry} 0 1 ${rev ? 1 : 0} ${-2 * rx} 0Z`;
};

function shape(cp, bottomShift = 0, x = 60, st = 80) {
  const ch = String.fromCodePoint(cp);
  const desc = 'gjpqy'.includes(ch);
  const lower = /[a-z]/.test(ch);
  const top = lower ? 500 : 700;
  const bot = desc ? -200 : 0;
  const w = 'mw'.includes(ch.toLowerCase()) ? 640 : 'il1'.includes(ch) ? 90 : 460;
  const y0 = -top + bottomShift, hh = top - bot;
  let d;
  if ('oOcCeQ0'.includes(ch) || 'aGDS8369'.includes(ch)) d = oval(x + w / 2, y0 + hh / 2, w / 2, hh / 2) + oval(x + w / 2, y0 + hh / 2, w / 2 - st, hh / 2 - st, true);
  else if ('Il1i'.includes(ch)) d = rect(x, y0, st, hh);
  else if ('TtY'.includes(ch)) d = rect(x + w / 2 - st / 2, y0, st, hh) + rect(x, y0, w, st);
  else if ('LEF'.includes(ch)) d = rect(x, y0, st, hh) + rect(x, y0 + hh - st, w, st) + (ch === 'L' ? '' : rect(x, y0, w, st) + rect(x, y0 + hh / 2 - st / 2, w * 0.8, st));
  else d = rect(x, y0, st, hh) + rect(x + w - st, y0, st, hh) + rect(x, y0 + hh / 2 - st / 2, w, st) + (desc ? oval(x + w / 2, y0 + hh * 0.3, w / 2, hh * 0.3) : '');
  return { d, ink: w };
}

// Browser-only approximation of myfonty-core's metadata_advice / bump_version (the real ones are Rust).
const FONT_VERSION = /^(\d{1,5})\.(\d{1,3})$/;
const d = (severity, code, message) => ({ severity, code, message, file: null, glyph: null });
function mockAdvice(cfg) {
  const n = cfg.names, out = [];
  if (!n.family.trim() || n.family.trim() === 'MyFont') out.push(d('warning', 'MF050', n.family.trim() ? 'names.family is still the default "MyFont"; give the font its own name' : 'names.family is empty; give the font a name'));
  if (!n.copyright.trim()) out.push(d('warning', 'MF051', 'names.copyright is empty; add a copyright notice such as "Copyright (c) 2026 Your Name"'));
  if (!n.license.trim() && !n.license_url.trim()) out.push(d('warning', 'MF052', 'neither names.license nor names.license_url is set; say how the font may be used'));
  if (n.vendor_id.trim().toUpperCase() === 'NONE' || !/^[\x20-\x7e]{4}$/.test(n.vendor_id)) out.push(d('warning', 'MF053', `names.vendor_id \`${n.vendor_id}\` is the placeholder or not four printable ASCII characters; use your own four-character code`));
  if (!FONT_VERSION.test(n.version.trim())) out.push(d('warning', 'MF054', `names.version \`${n.version}\` is not of the form Major.Minor (for example 1.000, without a "Version" prefix)`));
  if (!n.designer.trim()) out.push(d('info', 'MF055', 'names.designer is empty; credit the designer'));
  for (const f of ['designer_url', 'vendor_url', 'license_url']) if (n[f].trim() && !/^https?:\/\/\S+$/i.test(n[f].trim())) out.push(d('info', 'MF056', `names.${f} \`${n[f].trim()}\` is not an http:// or https:// URL`));
  if (n.family.trim().length > 31) out.push(d('info', 'MF058', `names.family is ${n.family.trim().length} characters; older Windows programs cut family and style names at 31`));
  if (cfg.output.bump_version !== 'none' && !FONT_VERSION.test(n.version.trim())) out.push(d('warning', 'MF059', `output.bump_version is set but names.version \`${n.version}\` is not Major.Minor, so it will not be bumped`));
  return out;
}
function mockBump(version, kind) {
  const m = FONT_VERSION.exec(version.trim());
  if (!m || kind === 'none') return null;
  let t = Number(m[1]) * 1000 + Number(m[2].padEnd(3, '0'));
  t = kind === 'patch' ? t + 1 : kind === 'minor' ? (Math.floor(t / 10) + 1) * 10 : (Math.floor(t / 1000) + 1) * 1000;
  return `${Math.floor(t / 1000)}.${String(t % 1000).padStart(3, '0')}`;
}
const isProjectFile = (p) => /\.(toml|json|myfonty)$/i.test(p);

const base = (p) => p.split('/').filter(Boolean).pop() || 'Folder';

// Browser-only approximation of weight synthesis: stems get thicker or thinner linearly with the weight.
const strokeAt = (cfg, w) => Math.max(14, Math.round(80 + (w - cfg.style.weight) * 0.14 * (cfg.synthesis?.strength ?? 1)));
const baseNameOf = (cfg) => cfg.names.subfamily || (cfg.style.weight >= 600 ? 'Bold' : 'Regular');
function mockWeights(cfg) {
  if (!cfg.masters?.length) return [];
  const all = [{ name: baseNameOf(cfg), weight: cfg.style.weight, synthetic: false }, ...cfg.masters.map((m) => ({ name: m.name, weight: m.weight, synthetic: !m.dir })), ...(cfg.instances ?? []).map((i) => ({ name: i.name, weight: i.weight, synthetic: true }))];
  return all.sort((a, b) => a.weight - b.weight);
}
const rangeOf = (cfg) => { const w = [cfg.style.weight, ...(cfg.masters ?? []).map((m) => m.weight)]; return [Math.min(...w), Math.max(...w)]; };

// Browser-only coverage rule: with an italic folder every fourth glyph has no drawing (it is slanted instead).
const mockDrawn = (cfg, stem) => !!cfg.italic?.dir && stems.indexOf(stem) % 4 !== 0;
function makePreview(cfg, weight = null, italic = false) {
  SHEAR = italic ? Math.tan(((cfg.italic?.angle ?? 12) * Math.PI) / 180) : 0;
  const pv = makePreviewInner(cfg, weight);
  SHEAR = 0;
  pv.italic = italic;
  if (cfg.italic?.enabled) {
    const named = pv.glyphs.filter((g) => !g.generated);
    const drawnNames = named.filter((g) => mockDrawn(cfg, stems.find((s) => g.source?.endsWith(`/${s}.svg`)) ?? '')).map((g) => g.name);
    pv.italic_info = { angle: cfg.italic.angle, drawn: drawnNames, synthesized: named.map((g) => g.name).filter((n) => !drawnNames.includes(n)) };
  }
  return pv;
}
function makePreviewInner(cfg, weight = null) {
  const wt = weight ?? cfg.style.weight;
  const pv = { family: cfg.names.family, units_per_em: 1000, ascent: cfg.metrics.ascent, descent: cfg.metrics.descent, cap_height: cfg.metrics.cap_height, x_height: 500, glyphs: [], diagnostics: [] };
  pv.glyphs.push({ name: '.notdef', codepoints: [], generated: true, advance: 600, lsb: 60, rsb: 60, path_d: rect(60, -700, 480, 700) + rect(120, -640, 360, 580), source: null });
  pv.glyphs.push({ name: 'space', codepoints: [0x20], generated: true, advance: 250, lsb: 0, rsb: 0, path_d: '', source: null });
  for (const stem of stems) {
    const ov = cfg.glyphs[stem] ?? {};
    if (ov.ignore) continue;
    const cp = cpOf(stem);
    const mapped = cp != null;
    // Automatic bearings: base 60 scaled by looseness (auto), fixed 50 (uniform), 60 (keep), plus tracking.
    const sp = cfg.spacing ?? DEFAULTS.spacing;
    const auto = Math.round((sp.mode === 'auto' ? 60 * sp.looseness : sp.mode === 'uniform' ? 50 : 60) + sp.tracking);
    const lsb = ov.lsb ?? auto, rsb = ov.rsb ?? auto;
    const s = mapped ? shape(cp, -(ov.bottom ?? 0), lsb, strokeAt(cfg, wt)) : { d: oval(lsb + 280, -350, 280, 280) + oval(lsb + 280, -350, 200, 200, true), ink: 560 };
    pv.glyphs.push({ name: ov.name || (mapped ? String.fromCodePoint(cp) : stem), codepoints: mapped ? [cp] : [], generated: false, advance: ov.advance ?? (lsb + s.ink + rsb), lsb, rsb, path_d: s.d, source: `${cfg.input.dir}/${stem}.svg` });
  }
  Object.assign(pv, mockKerning(cfg, pv));
  pv.weights = mockWeights(cfg);
  if (pv.weights.length) {
    pv.weight = wt; pv.weight_range = rangeOf(cfg);
    for (const m of cfg.masters.filter((x) => x.dir)) {
      pv.diagnostics.push(
        { severity: 'warning', code: 'MF071', message: `master \`${m.name}\` has no drawing for \`g\`; the base shape is used for this weight`, file: null, glyph: 'g' },
        { severity: 'warning', code: 'MF072', message: `master \`${m.name}\`: \`B\` does not match the base outline structure; held flat at the base shape`, file: `${m.dir}/B.svg`, glyph: null },
        { severity: 'info', code: 'MF073', message: `master \`${m.name}\`: \`S\` was repaired to interpolate with the base`, file: null, glyph: 'S' });
    }
  }
  pv.diagnostics.push(
    { severity: 'info', code: 'MF060', message: 'Automatic spacing measured 52 glyphs at depth 15% of the x-height', file: null, glyph: null },
    { severity: 'warning', code: 'MF061', message: 'Spacing mode `keep` found no side bearings in 3 files; their ink touches the artboard edge', file: null, glyph: null },
    { severity: 'info', code: 'MF062', message: 'Kerning: 118 pairs generated, 9 clamped to kern_limit 300', file: null, glyph: null },
    { severity: 'warning', code: 'MF063', message: 'Right side bearing of `A` is negative (-12); neighbours will overlap it', file: null, glyph: 'A' },
    { severity: 'warning', code: 'MF013', message: '`logo.svg` has no Unicode mapping; kept unencoded', file: `${cfg.input.dir}/logo.svg`, glyph: null },
    { severity: 'info', code: 'MF030', message: 'Vertical mode resolved to tight (62% share one viewBox height)', file: null, glyph: null },
    { severity: 'warning', code: 'MF021', message: 'Gradient fill flattened to its first stop', file: `${cfg.input.dir}/U+0047.svg`, glyph: null },
  );
  return pv;
}

// Synthetic kerning: classic pairs plus a generated grid, then the manual pairs (which win).
function mockKerning(cfg, pv) {
  const sp = cfg.spacing ?? DEFAULTS.spacing;
  const byName = new Map(pv.glyphs.map((g) => [g.name, g]));
  const resolve = (t) => {
    const cp = /^U\+[0-9a-f]{4,6}$/i.test(t) ? parseInt(t.slice(2), 16) : Array.from(t).length === 1 ? t.codePointAt(0) : null;
    return (cp != null && pv.glyphs.find((g) => g.codepoints.includes(cp))?.name) || (byName.has(t) ? t : null);
  };
  const pairs = new Map();
  if (sp.kerning === 'auto') {
    const lefts = 'AFLPTVWY', rights = 'AOUVWYaceorsuvwy.,';
    for (const l of lefts) for (const r of rights) {
      if (!byName.has(l) || !byName.has(r)) continue;
      let v = -Math.round(((l.charCodeAt(0) * 7 + r.charCodeAt(0) * 13) % 17) * 6 * sp.looseness);
      if (Math.abs(v) < sp.kern_threshold) continue;
      if (sp.kern_limit) v = Math.max(v, -sp.kern_limit);
      pairs.set(l + '\0' + r, { left: l, right: r, value: v });
    }
    for (const [l, r, v] of [['A', 'V', -85], ['A', 'T', -70], ['T', 'o', -95], ['L', 'T', -80], ['P', 'A', -75]]) if (byName.has(l) && byName.has(r)) pairs.set(l + '\0' + r, { left: l, right: r, value: v });
  }
  for (const k of cfg.kerning ?? []) {
    const l = resolve(k.left), r = resolve(k.right);
    if (l && r) pairs.set(l + '\0' + r, { left: l, right: r, value: k.value });
  }
  const all = [...pairs.values()];
  return { kerning: all.slice(0, 500), kerning_count: all.length };
}

function makeScan(cfg) {
  const mapOf = (stem) => {
    if (stem === 'f_i') return { kind: 'ligature', codepoints: [0x66, 0x69], tag: null, base_kind: null };
    if (stem === 'g.alt') return { kind: 'alternate', codepoints: [0x67], tag: 'alt', base_kind: 'codepoint' };
    const cp = cpOf(stem);
    return cp == null ? { kind: 'unmapped', codepoints: [], tag: null, base_kind: null } : { kind: 'codepoint', codepoints: [cp], tag: null, base_kind: null };
  };
  const masters = (cfg.masters ?? []).length ? [
    { name: baseNameOf(cfg), weight: cfg.style.weight, base: true, dir: cfg.input.dir, synthetic: false, files: stems.length, missing: [], extra: [], diagnostics: [] },
    ...cfg.masters.map((m) => ({ name: m.name, weight: m.weight, base: false, dir: m.dir ?? null, synthetic: !m.dir, files: m.dir ? stems.length - 2 : 0, missing: m.dir ? ['g', 'U+0067'].slice(0, 1) : [], extra: [], diagnostics: [] })),
  ].sort((a, b) => a.weight - b.weight) : [];
  const out = { entries: stems.map((stem) => ({ file: `${cfg.input.dir}/${stem}.svg`, stem, glyph_name: stem, mapping: mapOf(stem) })), diagnostics: [], masters };
  if (cfg.italic?.enabled || cfg.italic?.dir) {
    const fallback = stems.filter((s) => !mockDrawn(cfg, s));
    out.italic = { enabled: !!cfg.italic.enabled, angle: cfg.italic.angle, dir: cfg.italic.dir, files: cfg.italic.dir ? stems.length - fallback.length + 1 : 0, drawn: stems.length - fallback.length, synthesized: fallback.length, total: stems.length, fallback, extra: cfg.italic.dir ? ['U+00E9'] : [], diagnostics: [] };
  }
  return out;
}

const handlers = {
  get_default_config: () => structuredClone(DEFAULTS),
  open_folder: ({ dir }) => { const c = structuredClone(DEFAULTS); c.input.dir = dir; c.output.dir = `${dir}/dist`; c.names.family = base(dir); return { config: c, project_path: null, name: base(dir) }; },
  load_config_file: ({ path }) => {
    if (!isProjectFile(path)) throw { kind: 'config', message: `${path} is not a .toml, .json or .myfonty project file`, diagnostics: [] };
    const c = structuredClone(DEFAULTS); c.input.dir = path.replace(/\/[^/]*$/, ''); c.names.family = 'Saved Project'; c.names.copyright = 'Copyright (c) 2026 Saved'; c.names.license_url = 'https://example.org/license'; c.names.vendor_id = 'SAVD'; c.names.designer = 'Ada';
    return { config: c, project_path: path, name: 'Saved Project' };
  },
  save_config_file: ({ path }) => path,
  path_kind: ({ path }) => (path.includes('missing') ? 'missing' : isProjectFile(path) ? 'file' : 'dir'),
  scan_folder: async ({ config }) => { await sleep(120); return makeScan(config); },
  preview_folder: async ({ config }) => { await sleep(250); return makePreview(config); },
  // Browser-only copy of core `standard_weight_family`.
  standard_weights: ({ config }) => {
    const names = { 300: 'Light', 400: 'Regular', 500: 'Medium', 600: 'SemiBold', 700: 'Bold', 800: 'ExtraBold', 900: 'Black' };
    const base = config.style.weight;
    const ws = [300, 400, 500, 600, 700, 800, 900].filter((w) => w !== base);
    const lo = Math.min(base, ...ws), hi = Math.max(base, ...ws);
    const masters = [], instances = [];
    for (const w of ws) (w === lo || w === hi ? masters : instances).push(w === lo || w === hi ? { name: names[w], weight: w, dir: null, grow: null } : { name: names[w], weight: w });
    const detected = 600;
    const plan = {
      method: 'letters', confidence: 'high', stem: 130.6, stem_percent: 18.7, reference: 'cap height', reference_height: 700,
      implied_weight: 598, detected_weight: detected, detected_name: names[detected], declared_weight: base, declared_name: names[base] ?? String(base),
      disagrees: Math.abs(detected - base) >= 150, base_weight: config.synthesis?.detect_weight && Math.abs(detected - base) >= 150 ? detected : base,
      base_name: names[base] ?? String(base), masters, instances,
      dropped: config.synthesis?.limit_range === false ? [] : [{ weight: 300, name: 'Light', reason: 'it needs -32.6 units per side and 8% of the glyphs would lose counters or strokes to it' }],
      reach_thicken: null, reach_thin: null, diagnostics: [],
    };
    return { masters, instances, plan };
  },
  // Browser-only stand-in for the core plan: pretends every design measures 18.7% of the cap height.
  plan_weights: ({ config }) => {
    const fam = handlers.standard_weights({ config });
    return fam.plan;
  },
  preview_weight: async ({ config, weight }) => { await sleep(150); return makePreview(config, weight); },
  preview_italic: async ({ config, weight }) => {
    await sleep(200);
    if (!config.italic?.enabled) throw { kind: 'config', message: 'italic.enabled is off: there is no italic to preview', diagnostics: [] };
    return makePreview(config, weight, true);
  },
  // Browser-only copies of the core's `italic_defaults` and `detect_italic_lean`.
  italic_defaults: () => ({ angle: 12, min_angle: -30, max_angle: 30 }),
  detect_italic_lean: async ({ config }) => {
    await sleep(200);
    const drawn = config.italic?.dir ? 9.5 : null;
    return { upright: 0.4, drawn, suggested: drawn != null ? Math.round(drawn) : 12, note: drawn != null ? `the drawn italic glyphs lean about ${drawn.toFixed(1)} degrees` : 'no lean found to measure; 12 degrees is the usual slant' };
  },
  build_font: async ({ config }) => {
    const steps = [['import', 'Importing SVG glyphs'], ['build', 'Building font tables'], ['validate', 'Validating'], ['encode', 'Encoding formats'], ['write', 'Writing files'], ['done', 'Done']];
    for (const [stage, message] of steps) { emit('progress', { stage, current: 0, total: 1, message }); await sleep(450); emit('progress', { stage, current: 1, total: 1, message }); }
    const base_ = config.names.family.replace(/\s+/g, '') + '-Regular';
    const sizes = { ttf: 18432, otf: 15200, woff: 8800, woff2: 6400, eot: 18700, svg: 52000 };
    const weights = mockWeights(config);
    const artifacts = [];
    const withItalic = !!config.italic?.enabled;
    const italicName = (n) => (n === 'Regular' ? 'Italic' : `${n}Italic`);
    if (weights.length) {
      const fam = config.names.family.replace(/\s+/g, '');
      for (const italic of withItalic ? [false, true] : [false]) {
        const flag = italic ? { italic: true } : {};
        if (config.variable.enabled) for (const f of ['ttf', 'woff', 'woff2'].filter((x) => config.output.formats.includes(x))) artifacts.push({ file_name: `${fam}-${italic ? 'Italic-' : ''}VF.${f}`, format: f, size: Math.round(sizes[f] * 1.8), variable: true, ...flag });
        if (config.variable.static_instances) for (const w of weights) for (const f of config.output.formats) artifacts.push({ file_name: `${fam}-${italic ? italicName(w.name) : w.name}.${f}`, format: f, size: sizes[f], instance: w.name, weight: w.weight, ...flag });
      }
    } else {
      for (const f of config.output.formats) artifacts.push({ file_name: `${base_}.${f}`, format: f, size: sizes[f] });
      if (withItalic) for (const f of config.output.formats) artifacts.push({ file_name: `${config.names.family.replace(/\s+/g, '')}-Italic.${f}`, format: f, size: sizes[f], italic: true });
    }
    artifacts.push({ file_name: `${base_}.css`, format: null, size: 512 }, { file_name: `${base_}-specimen.html`, format: null, size: 9420 }, { file_name: 'myfonty.json', format: null, size: 700 });
    if (config.package?.enabled) artifacts.push({ file_name: `${config.package.name || config.names.family.replace(/\s+/g, '') + '-' + config.names.version}.zip`, format: null, size: 23456 });
    const new_version = mockBump(config.names.version, config.output.bump_version);
    return { family: config.names.family, subfamily: 'Regular', version: config.names.version, new_version, glyph_count: 91, kerning_pairs: 118, output_dir: config.output.dir, artifacts, weights, ...(withItalic ? { italic: { angle: config.italic.angle, drawn: config.italic.dir ? Math.round(stems.length * 0.75) : 0, synthesized: config.italic.dir ? Math.ceil(stems.length / 4) : stems.length } } : {}), diagnostics: [...mockAdvice(config), { severity: 'info', code: 'MF100', message: 'OS/2 xAvgCharWidth computed from 90 glyphs', file: null, glyph: null }] };
  },
  // Browser-only copy of the core catalog and its recognition (the real ones are in myfonty-core).
  license_options: () => MOCK_LICENSES,
  recognize_license: ({ license, licenseUrl }) => {
    const t = `${license} ${licenseUrl}`.toLowerCase();
    return (/open font licen|\bofl\b|openfontlicense|scripts\.sil\.org/.test(t) && 'ofl') || (/apache/.test(t) && 'apache-2.0') || (/\bmit\b/.test(t) && 'mit') || (/cc0|publicdomain\/zero/.test(t) && 'cc0') || (/cc by|licenses\/by\/4/.test(t) && 'cc-by-4.0') || (/all rights reserved|proprietary/.test(t) && 'proprietary') || null;
  },
  package_build: async ({ config }) => {
    await sleep(250);
    const name = `${config.package.name || config.names.family.replace(/\s+/g, '') + '-' + config.names.version}.zip`;
    return { family: config.names.family, subfamily: 'Regular', version: config.names.version, glyph_count: 91, kerning_pairs: 118, output_dir: config.output.dir, weights: [], artifacts: [{ file_name: name, format: null, size: 23456 }], diagnostics: [d('info', 'MF120', `packaged 12 files (23 KB) into ${name}`)] };
  },
  pick_file: () => '/Users/you/Design/WebVentures/FONTLOG.txt',
  metadata_advice: ({ config }) => mockAdvice(config).filter((x) => !(config.ignore ?? []).includes(x.code)),
  update_project_version: ({ path, version }) => { window.__mockSaved = { path, version }; return null; },
  validate_font: async () => { await sleep(100); return [{ severity: 'warning', code: 'MF210', message: 'name table: license text is empty', file: null, glyph: null }]; },
  read_font_bytes: () => { throw { kind: 'io', message: 'No font bytes in the browser mock.', diagnostics: [] }; },
  reveal_in_file_manager: () => null,
  pick_folder: () => '/Users/you/Design/WebVentures',
  pick_project_file: () => '/Users/you/Design/WebVentures/myfonty.toml',
  pick_save_project: ({ fileName }) => `/Users/you/Design/WebVentures/${fileName || 'myfonty.toml'}`,
  set_document_state: ({ title }) => { document.title = title; },
  quit_app: () => null,
};

// `?real=1` replays JSON captured from the real backend (see the ignored e2e test in src-tauri:
// MYFONTY_DUMP_DIR=... writes config/scan/preview/report/validation .json and font.ttf).
// Put them in ui/dev/real/ (git-ignored by convention) to inspect real data in a browser.
if (new URLSearchParams(location.search).has('real')) {
  const get = async (n) => (await fetch(`./dev/real/${n}`)).json();
  Object.assign(handlers, {
    open_folder: async () => { const config = await get('config.json'); return { config, project_path: null, name: config.names.family }; },
    scan_folder: () => get('scan.json'),
    preview_folder: () => get('preview.json'),
    validate_font: () => get('validation.json'),
    read_font_bytes: async () => (await fetch('./dev/real/font.ttf')).arrayBuffer(),
    build_font: async () => {
      for (const stage of ['import', 'build', 'validate', 'encode', 'write', 'done']) { emit('progress', { stage, current: 1, total: 1, message: stage }); await sleep(250); }
      return get('report.json');
    },
  });
}

// ---- install (browser-only approximation of myfonty-core's install; the real one writes font files) ----
// The first install succeeds; installing again without `overwrite` answers `already-installed`
// (a conflict: one changed file, one identical, one older file), with `overwrite` it replaces.
const mockOS = /Mac/i.test(navigator.platform) ? 'macos' : /Win/i.test(navigator.platform) ? 'windows' : 'linux';
const MOCK_PLATFORM = {
  macos: { platform: 'macos', label: 'macOS', computer: 'Mac', file_manager: 'Finder', hint: 'Restart apps that were already open so they notice the new font. Font Book lists it under "User".', dir: '/Users/you/Library/Fonts' },
  windows: { platform: 'windows', label: 'Windows', computer: 'PC', file_manager: 'File Explorer', hint: 'Restart apps that were already open so they notice the new font.', dir: 'C:\\Users\\you\\AppData\\Local\\Microsoft\\Windows\\Fonts' },
  linux: { platform: 'linux', label: 'Linux', computer: 'computer', file_manager: 'Files', hint: 'Restart apps that were already open so they notice the new font; some need a log-out.', dir: '/home/you/.local/share/fonts/MyFonty/MyFont' },
}[mockOS];
const mockInstall = { last: null, installed: null };
const buildOnce = handlers.build_font;
handlers.build_font = async (a) => (mockInstall.last = await buildOnce(a));
const mockFiles = (report, { format, variable }) => report.artifacts
  .filter((a) => (format ? a.format === format : a.format === 'ttf') && !!a.variable === !!variable && (a.format === 'ttf' || a.format === 'otf'))
  .map((a) => ({ file_name: a.file_name, path: `${MOCK_PLATFORM.dir}/${a.file_name}`, family: report.family, style: `${a.instance ?? report.subfamily}${a.italic ? ' Italic' : ''}`, version: report.version, variable: !!a.variable, format: a.format, size: a.size, replaced: false, unchanged: false }));
Object.assign(handlers, {
  platform_info: () => { const { dir: _dir, ...info } = MOCK_PLATFORM; return info; },
  install_fonts: async ({ format, variable, overwrite }) => {
    await sleep(250);
    const r = mockInstall.last;
    if (!r) throw { kind: 'config', message: 'Build the font first; then it can be installed.', diagnostics: [] };
    if (format && !['ttf', 'otf'].includes(format)) throw { kind: 'config', message: `\`${format}\` cannot be installed; choose ttf or otf`, diagnostics: [] };
    const files = mockFiles(r, { format, variable });
    if (!files.length) throw { kind: 'diagnostics', message: 'nothing to install', diagnostics: [{ severity: 'error', code: 'MF133', message: 'the build has no font of that kind to install', file: null, glyph: null }] };
    if (mockInstall.installed && !overwrite) {
      const old = mockInstall.installed;
      return {
        status: 'already-installed', family: r.family, destination: MOCK_PLATFORM.dir,
        files: [
          { path: files[0].path, file_name: files[0].file_name, same_content: false, managed: true, stale: false, installed_version: old.version, new_version: r.version },
          ...files.slice(1, 2).map((f) => ({ path: f.path, file_name: f.file_name, same_content: true, managed: true, stale: false, installed_version: old.version, new_version: r.version })),
          { path: `${MOCK_PLATFORM.dir}/${r.family}-Old.ttf`, file_name: `${r.family}-Old.ttf`, same_content: false, managed: true, stale: true, installed_version: old.version, new_version: null },
        ],
        summary: `installed version ${old.version}, new version ${r.version}`,
      };
    }
    const replaced = !!mockInstall.installed;
    mockInstall.installed = { version: r.version, destination: MOCK_PLATFORM.dir, files: files.map((f) => f.path) };
    return { status: 'installed', platform: MOCK_PLATFORM.platform, copy_only: false, destination: MOCK_PLATFORM.dir, files: files.map((f) => ({ ...f, replaced })), hint: MOCK_PLATFORM.hint, diagnostics: [{ severity: 'info', code: 'MF130', message: `installed ${files.length} font file(s) of ${r.family} to ${MOCK_PLATFORM.dir}`, file: null, glyph: null }] };
  },
  uninstall_fonts: async () => {
    await sleep(150);
    const r = mockInstall.last;
    if (!r) throw { kind: 'config', message: 'Build the font first; then it can be installed.', diagnostics: [] };
    const was = mockInstall.installed;
    mockInstall.installed = null;
    return { platform: MOCK_PLATFORM.platform, entries: [{ family: r.family, installed: !!was, removed: was?.files ?? [], missing: [] }], diagnostics: [] };
  },
  install_status: async () => {
    const r = mockInstall.last, i = mockInstall.installed;
    return { family: r?.family ?? '', installed: !!i, destination: i?.destination ?? null, version: i?.version ?? null, files: i?.files ?? [] };
  },
});

window.__TAURI__ = {
  core: { invoke: async (cmd, args) => { const f = handlers[cmd]; if (!f) throw { kind: 'other', message: `mock: unknown command ${cmd}` }; return f(args ?? {}); } },
  event: { listen: async (event, cb) => { if (!listeners.has(event)) listeners.set(event, new Set()); listeners.get(event).add(cb); return () => listeners.get(event).delete(cb); } },
};
window.__mockEmit = emit;
