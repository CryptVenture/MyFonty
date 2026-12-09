// Multi-weight helpers: presets, client-side checks, grouping of build artifacts, tester plan and
// per-master coverage. Pure (no DOM), so `node --test ui/tests` can check them. The rules mirror
// myfonty-core's `validate_weights`; the backend stays the authority and repeats every check.

export const WEIGHT_MIN = 1;
export const WEIGHT_MAX = 1000;
export const SYNTH = { strength: [0.1, 4], contrast: [0, 1], miter: [1, 20] };

export const PRESETS = [
  { name: 'Thin', weight: 100 }, { name: 'ExtraLight', weight: 200 }, { name: 'Light', weight: 300 },
  { name: 'Regular', weight: 400 }, { name: 'Medium', weight: 500 }, { name: 'SemiBold', weight: 600 },
  { name: 'Bold', weight: 700 }, { name: 'ExtraBold', weight: 800 }, { name: 'Black', weight: 900 },
];

const lc = (s) => String(s ?? '').trim().toLowerCase();
/** Style name as it appears in file names (whitespace dropped), compared without case. */
const filePart = (s) => String(s ?? '').replace(/\s+/g, '').replace(/[^A-Za-z0-9._-]/g, '_').toLowerCase();

/** Name of the base master: the project's style name, else derived like the backend does. */
export function baseName(cfg) {
  const s = (cfg.names?.subfamily ?? '').trim();
  if (s) return s;
  // The same rule as the core's `weight_name`: the standard name of the nearest hundred.
  const w = cfg.style?.weight ?? 400;
  const name = w < 150 ? 'Thin' : w < 250 ? 'ExtraLight' : w < 350 ? 'Light' : w < 450 ? 'Regular' : w < 550 ? 'Medium'
    : w < 650 ? 'SemiBold' : w < 750 ? 'Bold' : w < 850 ? 'ExtraBold' : w < 950 ? 'Black' : 'ExtraBlack';
  return name;
}

// `synthesis.auto_weights` with no listed masters: the backend decides the family (its rule is the
// only one), the UI keeps the last answer here, keyed by what the answer depends on.
let auto = { key: '', masters: [], instances: [], plan: null };
export const autoKey = (cfg) => [cfg?.style?.weight, cfg?.names?.subfamily ?? '', cfg?.style?.italic ? 1 : 0, cfg?.input?.dir ?? '',
  cfg?.synthesis?.detect_weight ? 1 : 0, cfg?.synthesis?.limit_range === false ? 0 : 1, cfg?.synthesis?.strength ?? 1].join('|');
/** Does the project ask for automatic weights that are not listed yet? */
export const wantsAuto = (cfg) => !!cfg?.synthesis?.auto_weights && !(cfg?.masters?.length > 0);
export function setAutoFamily(cfg, family) { auto = { key: autoKey(cfg), masters: family?.masters ?? [], instances: family?.instances ?? [], plan: family?.plan ?? null }; }
/** The backend's last weight plan for this project (measured weight, dropped weights), or null while unknown. */
export const autoPlan = (cfg) => (autoFamilyKnown(cfg) ? auto.plan : null);

/**
 * What to tell the user about a weight plan (the core's `WeightPlanReport`). Pure: the rules live in
 * the core, this only words them.
 * @returns {{detected: string|null, warning: string|null, canUseDetected: boolean, unknown: string|null,
 *            made: string[], dropped: {weight: number, name: string, reason: string}[]}}
 */
export function describePlan(plan) {
  const out = { detected: null, warning: null, canUseDetected: false, unknown: null, made: [], dropped: [] };
  if (!plan) return out;
  const pct = Number.isFinite(plan.stem_percent) ? plan.stem_percent.toFixed(1) : null;
  if (plan.method === 'unknown' || plan.detected_weight == null) {
    out.unknown = plan.method === 'unknown'
      ? 'The weight of this design could not be measured (no strokes found), so the base is kept exactly as drawn and no other weights are made.'
      : null;
  } else if (plan.method === 'strokes') {
    out.detected = `Stroke thickness ${pct ?? '?'}% of the ${plan.reference}: enough to scale weights, not to tell which weight it is. Declared ${plan.declared_name} ${plan.declared_weight} is used.`;
  } else {
    out.detected = `Detected: ${plan.detected_name} (stem ${pct}% of ${plan.reference === 'cap height' ? 'cap height' : plan.reference})`;
    if (plan.disagrees) {
      out.warning = `You declared ${plan.declared_name} ${plan.declared_weight}, but this design measures ${plan.detected_name} ${plan.detected_weight}. Lighter and bolder weights are made relative to the declared one, so they may look too heavy or too light.`;
      out.canUseDetected = plan.declared_weight !== plan.detected_weight;
    }
  }
  const all = [...(plan.masters ?? []).map((m) => ({ ...m, how: 'synthesized' })), ...(plan.instances ?? []).map((i) => ({ ...i, how: 'interpolated' }))];
  all.push({ name: plan.base_name, weight: plan.base_weight, how: 'your drawing' });
  out.made = all.sort((a, b) => a.weight - b.weight).map((w) => `${w.name} ${w.weight} (${w.how})`);
  out.dropped = (plan.dropped ?? []).map((d) => ({ weight: d.weight, name: d.name, reason: d.reason }));
  return out;
}

/** The project with `style.weight` set to the detected weight (a new object; the input is untouched). */
export function useDetectedWeight(cfg, plan) {
  if (!plan || plan.detected_weight == null) return cfg;
  return { ...cfg, style: { ...cfg.style, weight: plan.detected_weight }, masters: [], instances: [] };
}
export const autoFamilyKnown = (cfg) => auto.key === autoKey(cfg);
/** The project as the build will see it: automatic weights filled in (once the backend has said which). */
export function effectiveCfg(cfg) {
  if (!wantsAuto(cfg) || !autoFamilyKnown(cfg)) return cfg;
  return { ...cfg, masters: auto.masters, instances: (cfg.instances?.length ? cfg.instances : auto.instances) };
}

export const hasMasters = (cfg) => (effectiveCfg(cfg)?.masters?.length ?? 0) > 0;

/** The closest preset for a weight (used for the preset select). */
export function presetFor(weight) {
  return PRESETS.find((p) => p.weight === weight) ?? null;
}

/** First preset whose weight and name are not taken yet (a sensible default for "Add weight"). */
export function nextMaster(cfg) {
  const used = new Set([cfg.style?.weight, ...(cfg.masters ?? []).map((m) => m.weight)]);
  const names = new Set([lc(baseName(cfg)), ...(cfg.masters ?? []).map((m) => lc(m.name))]);
  const free = PRESETS.filter((p) => !used.has(p.weight) && !names.has(lc(p.name)));
  // Prefer Bold, then Light: the two weights most families start with.
  const pick = ['Bold', 'Light'].map((n) => free.find((p) => p.name === n)).find(Boolean) ?? free[0];
  return pick ? { name: pick.name, weight: pick.weight, dir: null, grow: null } : { name: '', weight: 500, dir: null, grow: null };
}

const intOk = (w) => Number.isInteger(w) && w >= WEIGHT_MIN && w <= WEIGHT_MAX;
const nameProblem = (n) => {
  if (!String(n ?? '').trim()) return 'Give this weight a name, for example Bold.';
  if (/[\\/\x00-\x1f]/.test(n) || n.includes('..')) return 'Use a plain style name: no slashes, “..” or control characters.';
  if (n.length > 64) return 'Use at most 64 characters.';
  if (!/[A-Za-z0-9]/.test(n)) return 'The name needs at least one letter or digit.';
  return null;
};

/** Per-row messages (`null` = fine) for the masters and instances, plus project-level ones. */
export function validateWeights(cfg) {
  const masters = (cfg.masters ?? []).map(() => null);
  const instances = (cfg.instances ?? []).map(() => null);
  const general = [];
  const ms = cfg.masters ?? [], is = cfg.instances ?? [];
  if (!ms.length && !is.length) return { masters, instances, general, ok: true };
  const names = new Map([[filePart(baseName(cfg)), 'the base weight']]);
  const weights = new Map([[cfg.style?.weight, 'the base weight']]);
  ms.forEach((m, i) => {
    masters[i] = nameProblem(m.name);
    if (!masters[i] && !intOk(m.weight)) masters[i] = `The weight must be a whole number from ${WEIGHT_MIN} to ${WEIGHT_MAX}.`;
    if (!masters[i] && weights.has(m.weight)) masters[i] = `Weight ${m.weight} is already used by ${weights.get(m.weight)}.`;
    if (!masters[i] && names.has(filePart(m.name))) masters[i] = `The name “${m.name}” is already used by ${names.get(filePart(m.name))}.`;
    if (!masters[i] && m.dir != null && !String(m.dir).trim()) masters[i] = 'Choose the folder, or switch to “Synthesize from the base”.';
    if (!masters[i] && m.grow != null && !Number.isFinite(m.grow)) masters[i] = 'Growth must be a number.';
    if (!masters[i]) { weights.set(m.weight, `“${m.name}”`); names.set(filePart(m.name), `“${m.name}”`); }
  });
  const all = [cfg.style?.weight, ...ms.map((m) => m.weight)].filter(Number.isFinite);
  const lo = Math.min(...all), hi = Math.max(...all);
  const seenInst = new Set();
  is.forEach((x, i) => {
    instances[i] = nameProblem(x.name);
    if (!instances[i] && !intOk(x.weight)) instances[i] = `The weight must be a whole number from ${WEIGHT_MIN} to ${WEIGHT_MAX}.`;
    if (!instances[i] && weights.has(x.weight)) instances[i] = `Weight ${x.weight} already is a style (${weights.get(x.weight)}). Remove this one or pick another weight.`;
    if (!instances[i] && !ms.length) instances[i] = 'Add at least one extra weight first: instances sit between weights.';
    if (!instances[i] && (x.weight < lo || x.weight > hi)) instances[i] = `Weight ${x.weight} is outside ${lo} to ${hi}, the range of your weights.`;
    if (!instances[i] && seenInst.has(x.weight)) instances[i] = `Another instance already has weight ${x.weight}.`;
    if (!instances[i] && names.has(filePart(x.name))) instances[i] = `The name “${x.name}” is already used by ${names.get(filePart(x.name))}.`;
    if (!instances[i]) { seenInst.add(x.weight); names.set(filePart(x.name), `“${x.name}”`); }
  });
  if (ms.length && !cfg.variable?.enabled && !cfg.variable?.static_instances) general.push('Turn on the variable font or the static fonts: with both off nothing is built for these weights.');
  const ok = !general.length && ![...masters, ...instances].some(Boolean);
  return { masters, instances, general, ok };
}

/** A copy of the settings without the weight rows that are still being edited (blank name, weight
 *  not a number, ...), so the preview keeps working while a row is incomplete. */
export function previewConfig(cfg) {
  if (!hasMasters(cfg) && !(cfg.instances ?? []).length) return cfg;
  const v = validateWeights(cfg);
  const c = structuredClone(cfg);
  c.masters = cfg.masters.filter((_, i) => !v.masters[i]).map((m) => structuredClone(m));
  c.instances = (cfg.instances ?? []).filter((_, i) => !v.instances[i]).map((x) => structuredClone(x));
  if (!c.masters.length) c.instances = [];
  if (c.masters.length && !c.variable.enabled && !c.variable.static_instances) c.variable.static_instances = true;
  return c;
}

/** Weights of the project as scrubber stops, sorted: the base, every master and every instance. */
export function weightStops(source) {
  const cfg = effectiveCfg(source);
  if (!(cfg?.masters?.length > 0)) return [];
  const out = [{ name: baseName(cfg), weight: cfg.style.weight, kind: 'base' }];
  for (const m of cfg.masters) out.push({ name: m.name, weight: m.weight, kind: m.dir ? 'drawn' : 'synthetic' });
  for (const i of cfg.instances ?? []) out.push({ name: i.name, weight: i.weight, kind: 'instance' });
  return out.filter((s) => Number.isFinite(s.weight)).sort((a, b) => a.weight - b.weight);
}

/** `[min, max]` of the weight axis, from the preview when it knows it, else from the settings. */
export function weightRange(cfg, preview) {
  if (preview?.weight_range) return preview.weight_range;
  const w = weightStops(cfg).filter((s) => s.kind !== 'instance').map((s) => s.weight);
  return w.length ? [Math.min(...w), Math.max(...w)] : null;
}

/** Position of `weight` along the slider as a percentage (for the tick labels). */
export const tickPercent = (weight, [lo, hi]) => (hi > lo ? ((weight - lo) / (hi - lo)) * 100 : 0);

/** Name of the stop at (or the two stops around) `weight`, for the scrubber caption. */
export function describeWeight(cfg, weight) {
  const stops = weightStops(cfg);
  const hit = stops.find((s) => s.weight === weight);
  if (hit) return `${hit.name} ${weight}${hit.kind === 'synthetic' ? ' (synthesized)' : hit.kind === 'instance' ? ' (interpolated)' : ''}`;
  const below = [...stops].reverse().find((s) => s.weight < weight);
  const above = stops.find((s) => s.weight > weight);
  return below && above ? `${weight}, between ${below.name} and ${above.name}` : String(weight);
}

// ---- build report -------------------------------------------------------------------------------------

/** Build artifacts grouped for display: the variable font first, then each instance by weight. */
export function groupArtifacts(report) {
  const arts = report?.artifacts ?? [];
  const variable = arts.filter((a) => a.variable && a.format);
  const byInst = new Map();
  for (const a of arts) {
    if (a.variable || !a.format || a.instance == null) continue;
    const key = `${a.weight ?? ''}|${a.instance}`;
    if (!byInst.has(key)) byInst.set(key, { name: a.instance, weight: a.weight ?? null, files: [] });
    byInst.get(key).files.push(a);
  }
  const instances = [...byInst.values()].sort((a, b) => (a.weight ?? 0) - (b.weight ?? 0) || a.name.localeCompare(b.name));
  const rest = arts.filter((a) => !a.variable && (a.instance == null || !a.format));
  const total = (list) => list.reduce((n, a) => n + a.size, 0);
  const isItalic = (a) => a.italic === true;
  return {
    multi: variable.length > 0 || instances.length > 0,
    // `variable` and each instance's `files` list the upright and the italic files together (italic ones
    // flagged `italic: true`, listed after the upright ones), so an italic sits with its weight.
    variable: [...variable.filter((a) => !isItalic(a)), ...variable.filter(isItalic)],
    instances: instances.map((i) => ({ ...i, files: [...i.files.filter((a) => !isItalic(a)), ...i.files.filter(isItalic)] })),
    other: rest,
    hasItalic: arts.some((a) => isItalic(a) && a.format),
    variableBytes: total(variable),
    instanceBytes: total(instances.flatMap((i) => i.files)),
  };
}

/** Short description of a multi-weight build for toasts and the summary. */
export function weightsSummary(report) {
  const g = groupArtifacts(report);
  if (!g.multi) return '';
  const parts = [];
  if (g.variable.length) parts.push('variable font');
  if (g.instances.length) parts.push(`${g.instances.length} static style${g.instances.length === 1 ? '' : 's'}`);
  const text = parts.join(' and ');
  return g.hasItalic ? `${text}, each with an italic` : text;
}

// ---- tester -------------------------------------------------------------------------------------------

const PREFER = ['ttf', 'otf', 'woff2', 'woff'];
const byPrefer = (a, b) => PREFER.indexOf(a.format) - PREFER.indexOf(b.format);
const testable = (list) => list.filter((a) => PREFER.includes(a.format)).sort(byPrefer);

/**
 * What the tester offers for a build:
 *  - `variable`: a variable font was built; one weight slider over `range` (the loaded face gets
 *    `font-variation-settings: "wght" N`), `files` are the variable files to load.
 *  - `instances`: only static fonts; pick an instance, then one of its files.
 *  - `single`: an ordinary one-style build.
 */
export function testerPlan(report) {
  const g = groupArtifacts(report);
  const up = (list) => testable(list.filter((a) => !a.italic));
  const it = (list) => testable(list.filter((a) => a.italic));
  if (g.variable.length) {
    const ws = (report.weights ?? []).map((w) => w.weight);
    const fromInst = g.instances.map((i) => i.weight).filter(Number.isFinite);
    const all = ws.length ? ws : fromInst;
    const range = all.length ? [Math.min(...all), Math.max(...all)] : [WEIGHT_MIN, WEIGHT_MAX];
    return { mode: 'variable', files: up(g.variable), italicFiles: it(g.variable), hasItalic: it(g.variable).length > 0, range, stops: report.weights ?? [] };
  }
  if (g.instances.length) {
    const instances = g.instances.map((i) => ({ ...i, files: up(i.files), italicFiles: it(i.files) })).filter((i) => i.files.length);
    return { mode: 'instances', instances, hasItalic: instances.some((i) => i.italicFiles.length > 0) };
  }
  const all = testable(report?.artifacts ?? []).filter((a) => a.format);
  return { mode: 'single', files: all.filter((a) => !a.italic), italicFiles: all.filter((a) => a.italic), hasItalic: all.some((a) => a.italic) };
}

/** `font-variation-settings` value for the weight axis. */
export const wghtSetting = (w) => `"wght" ${Math.round(Number(w))}`;

/** FontFace weight descriptor covering the axis (`300 700`), so `font-weight` works too. */
export const faceWeight = ([lo, hi]) => `${lo} ${hi}`;

// ---- coverage of the weight folders -------------------------------------------------------------------

export const COVERAGE = {
  MF071: { id: 'missing', label: 'missing', help: 'This weight has no drawing for the glyph.' },
  MF072: { id: 'flat', label: 'held flat', help: 'The drawing is not compatible with the base, so this weight keeps the base shape.' },
  MF073: { id: 'repaired', label: 'repaired', help: 'The drawing was adjusted so it interpolates with the base.' },
};

const stemOfPath = (p) => {
  const b = String(p ?? '').split(/[\\/]/).pop();
  const i = b.lastIndexOf('.');
  return (i > 0 ? b.slice(0, i) : b).normalize('NFC');
};

/**
 * `Map<stem-or-glyph, { [masterName]: 'missing' | 'flat' | 'repaired' }>` from the importer's
 * diagnostics (MF071 missing, MF072 held flat, MF073 repaired; the message names the master) and the
 * folder scan (stems the base has and a master lacks).
 */
export function coverageMap(diagnostics, scanMasters = []) {
  const out = new Map();
  const put = (key, master, state) => {
    if (!key) return;
    if (!out.has(key)) out.set(key, {});
    const cur = out.get(key);
    // worst state wins: missing > held flat > repaired
    const rank = { missing: 3, flat: 2, repaired: 1 };
    if (!cur[master] || rank[state] > rank[cur[master]]) cur[master] = state;
  };
  const names = scanMasters.filter((m) => !m.base).map((m) => m.name).sort((a, b) => b.length - a.length);
  for (const m of scanMasters) for (const s of m.missing ?? []) put(s, m.name, 'missing');
  for (const d of diagnostics ?? []) {
    const cov = COVERAGE[d.code];
    if (!cov) continue;
    const master = names.find((n) => d.message.includes(`\`${n}\``) || d.message.includes(`“${n}”`) || d.message.includes(`'${n}'`) || d.message.includes(n));
    if (!master) continue;
    put(d.glyph, master, cov.id);
    if (d.file) put(stemOfPath(d.file), master, cov.id);
  }
  return out;
}

/** Folder-backed (drawn) weights, which are the ones with a coverage column. */
export const drawnMasters = (scanMasters) => (scanMasters ?? []).filter((m) => !m.base && !m.synthetic);

/** Coverage of one glyph (matching on stem or glyph name) as `[ [master, state], ... ]`. */
export function coverageOf(map, ...keys) {
  const found = {};
  for (const k of keys) Object.assign(found, map.get(k) ?? {});
  return Object.entries(found);
}
