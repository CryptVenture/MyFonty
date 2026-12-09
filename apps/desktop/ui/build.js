// Build view: summary, big Build button, progress by stage, results and validation.
import { state, on, emit } from './state.js';
import { h, clear, fmtBytes, joinPath, platformFileManager, chip, toast, debounce, basename } from './ui.js';
import { STAGES, METADATA_PATHS } from './schema.js';
import { fieldsFor } from './settings.js';
import { buildFont, packageBuild, validateFont, reveal, onProgress, pickFolder, asError, metadataAdvice, updateProjectVersion } from './api.js';
import { diagList, countBySeverity } from './diagnostics.js';
import { mergePackaged, zipArtifacts } from './package.js';
import { installSection } from './installview.js';
import { selectGlyph, glyphItems } from './glyphs.js';
import { groupArtifacts, weightsSummary, validateWeights, hasMasters, weightStops } from './weights.js';
import { italicOn, italicBuildLine, validateItalic, firstProblem } from './italics.js';

let ctx; // { goto(view), openSettings(id), edited() }
let root;
const el = {};
let maxStage = -1;

const EMPTY_BUILD = () => ({ running: false, stage: null, fraction: 0, message: '', report: null, error: null, validation: [], bump: null });

export function mountBuild(container, context) {
  ctx = context;
  root = container;
  on('project', () => { state.build = EMPTY_BUILD(); maxStage = -1; state.advice = []; render(); refreshAdvice(); });
  on('view', () => { if (state.view === 'build') renderMeta(); });
  on('build', renderDynamic);
  on('cfg-changed', () => { renderSummary(); scheduleAdvice(); });
  on('advice', () => { renderAdvice(); renderAction(); });
  onProgress((e) => {
    const i = STAGES.findIndex((s) => s.id === e.stage);
    if (i < 0) return;
    maxStage = Math.max(maxStage, i);
    const within = e.total > 0 ? Math.min(1, e.current / e.total) : 0;
    const f = (maxStage + (i === maxStage ? within : 0)) / (STAGES.length - 1);
    state.build.stage = STAGES[maxStage].id;
    state.build.fraction = Math.max(state.build.fraction, f);
    state.build.message = e.message;
    emit('build');
  });
  render();
}

// ---- metadata review (core::metadata_advice) -------------------------------------------------------

let adviceSeq = 0;
async function refreshAdvice() {
  const my = ++adviceSeq;
  let advice = [];
  if (state.cfg) advice = await metadataAdvice(state.cfg).catch(() => []);
  if (my !== adviceSeq) return;
  state.advice = advice;
  emit('advice');
}
const scheduleAdvice = debounce(refreshAdvice, 200);
const warningCount = () => state.advice.filter((d) => d.severity === 'warning').length;

/** A bare folder project has no output folder anybody chose: ask once, before the first build. */
async function chooseOutputFolder() {
  const c = state.cfg;
  if (state.suggestedOutput == null || c.output.dir !== state.suggestedOutput) { state.suggestedOutput = null; return true; }
  const dir = await pickFolder('Choose where to save the font files', c.input.dir).catch(() => null);
  if (!dir) { toast('Pick an output folder to build. Nothing was written.', 'info', 4000); return false; }
  state.suggestedOutput = null;
  if (dir !== c.output.dir) { c.output.dir = dir; ctx.edited('config', 'output.dir'); }
  renderSummary();
  return true;
}

export async function runBuild() {
  const b = state.build;
  if (b.running || !state.cfg) return;
  if (!state.cfg.output.formats.length) { toast('Choose at least one output format first.', 'error'); ctx.openSettings('output'); return; }
  const wv = validateWeights(state.cfg);
  if (!wv.ok) { toast([...wv.general, ...wv.masters, ...wv.instances].find(Boolean) ?? 'Check the Weights settings.', 'error', 6000); ctx.openSettings('weights'); return; }
  const iv = validateItalic(state.cfg, state.italicDefaults ?? undefined);
  if (!iv.ok) { toast(firstProblem(iv) ?? 'Check the Italics settings.', 'error', 6000); ctx.openSettings('italics'); return; }
  if (!(await chooseOutputFolder())) return;
  const warnings = warningCount();
  if (warnings) toast(`Building with ${warnings} metadata warning${warnings === 1 ? '' : 's'}. See the Metadata review.`, 'warning', 5000);
  ctx.goto('build');
  maxStage = -1;
  const wasDirty = state.dirty;
  Object.assign(b, { running: true, stage: 'scan', fraction: 0.02, message: 'Starting…', report: null, error: null, validation: [], bump: null });
  emit('build');
  try {
    const report = await buildFont(state.cfg);
    b.report = report;
    b.fraction = 1; b.stage = 'done'; b.message = 'Done';
    await applyBump(report, wasDirty);
    // Validate the fonts we just wrote (cheap; shows problems right next to the files).
    const fonts = report.artifacts.filter((a) => a.format === 'ttf' || a.format === 'otf');
    const found = await Promise.all(fonts.map((a) => validateFont(joinPath(report.output_dir, a.file_name)).then((d) => d.map((x) => ({ ...x, file: x.file ?? a.file_name }))).catch((e) => [{ severity: 'warning', code: 'UI', message: `Could not validate ${a.file_name}: ${asError(e).message}` }])));
    b.validation = found.flat();
    emit('tester-font');
    const multi = weightsSummary(report);
    toast(multi ? `Built ${report.family}: ${multi}` : `Built ${report.family} ${report.subfamily}`, 'success');
  } catch (e) {
    b.error = asError(e);
    b.fraction = 0;
  } finally {
    b.running = false;
    emit('build');
  }
}

/** Only called after a successful build. Core decided `report.new_version`; this puts it in the
 *  open project: saved straight into the project file when nothing else is unsaved, otherwise
 *  kept in the project and left for the user to save. */
async function applyBump(report, wasDirty) {
  const b = state.build;
  const kind = state.cfg.output.bump_version;
  if (!report.new_version) {
    b.bump = kind === 'none' ? { state: 'off' } : { state: 'skipped', version: report.version };
    return;
  }
  const from = report.version, to = report.new_version;
  state.cfg.names.version = to;
  if (state.projectPath && !wasDirty) {
    try {
      await updateProjectVersion(state.projectPath, to);
      b.bump = { state: 'saved', from, to, file: basename(state.projectPath) };
    } catch (e) {
      ctx.edited('config', 'names.version');
      b.bump = { state: 'unsaved', from, to, why: `could not write ${basename(state.projectPath)}: ${asError(e).message}` };
    }
    emit('cfg-changed');
  } else {
    ctx.edited('config', 'names.version');
    b.bump = { state: 'unsaved', from, to, why: state.projectPath ? 'the project has other unsaved changes' : 'this project has no file yet' };
  }
  renderMeta();
}

function render() {
  el.meta = h('section', { class: 'card-section meta-card', 'aria-labelledby': 'meta-h' });
  el.summary = h('section', { class: 'card-section summary', 'aria-labelledby': 'sum-h' });
  el.action = h('div', { class: 'build-action' });
  el.progress = h('section', { class: 'card-section', 'aria-label': 'Progress' });
  el.results = h('section', { class: 'results', 'aria-live': 'polite' });
  root.replaceChildren(h('div', { class: 'build-layout' },
    h('header', { class: 'panel-head' }, h('h2', { text: 'Build' }), h('p', { class: 'blurb', text: 'Check the font’s details, then write every selected format to the output folder.' })),
    el.meta, el.summary, el.action, el.progress, el.results));
  renderMeta();
  renderSummary();
  renderDynamic();
}

/** The Metadata card: the key Settings fields (same definitions), the version bump, and the live review. */
function renderMeta() {
  if (!el.meta || !state.cfg) return;
  el.advice = h('div', { class: 'advice-box' });
  el.meta.replaceChildren(
    h('div', { class: 'meta-head' },
      h('h3', { id: 'meta-h', text: 'Metadata' }),
      h('button', { type: 'button', class: 'btn btn-quiet btn-sm', onclick: () => ctx.openSettings('names'), text: 'Edit all in Settings' })),
    h('p', { class: 'hint', text: 'Stored in the font’s name table. Changes here are the same settings as in Settings.' }),
    h('div', { class: 'meta-fields' }, fieldsFor(METADATA_PATHS)),
    h('div', { class: 'meta-fields meta-bump' }, fieldsFor(['output.bump_version'])),
    el.advice);
  renderAdvice();
}

function renderAdvice() {
  if (!el.advice) return;
  const items = state.advice;
  const c = countBySeverity(items);
  el.advice.replaceChildren(
    h('div', { class: 'advice-head', role: 'status' },
      h('strong', { text: 'Review' }),
      chip(`${c.warning} warning${c.warning === 1 ? '' : 's'}`, c.warning ? 'warning' : 'ok'),
      chip(`${c.info} note${c.info === 1 ? '' : 's'}`, c.info ? 'info' : 'ok')),
    items.length
      ? h('ul', { class: 'advice', 'aria-label': 'Metadata review' }, items.map((d) => h('li', { class: `advice-item advice-${d.severity}` }, chip(d.code, d.severity), h('span', { text: d.message }),
        h('button', { type: 'button', class: 'btn btn-quiet btn-sm', title: `Silence ${d.code} for this project (Settings > Output formats > Ignored diagnostics)`, 'aria-label': `Ignore ${d.code}`, text: 'Ignore', onclick: () => ignoreCode(d.code) }))))
      : h('p', { class: 'empty-note', text: 'Nothing to improve: the metadata looks complete.' }));
}

/** Silence one diagnostic code for this project (stored in `ignore`, so it travels with the project file). */
function ignoreCode(code) {
  const list = state.cfg.ignore ?? (state.cfg.ignore = []);
  if (!list.includes(code)) list.push(code);
  ctx.edited('config', 'ignore');
  toast(`${code} is ignored for this project. Undo it under Settings > Output formats.`, 'info', 5000);
}

function renderSummary() {
  if (!el.summary || !state.cfg) return;
  const c = state.cfg;
  const names = c.names;
  el.summary.replaceChildren(
    h('h3', { id: 'sum-h', text: 'This build' }),
    h('dl', { class: 'facts facts-wide' },
      row('Font', `${names.family || 'Untitled'} ${names.subfamily || ''}`.trim(), () => ctx.openSettings('names')),
      ...(hasMasters(c) ? [row('Weights', weightLine(c), () => ctx.openSettings('weights'))] : []),
      ...(italicOn(c) ? [row('Italic', italicLine(c), () => ctx.openSettings('italics'))] : []),
      row('Formats', c.output.formats.length ? c.output.formats.map((f) => f.toUpperCase()).join(', ') : 'None selected', () => ctx.openSettings('output')),
      h('div', { class: 'fact' }, h('dt', { text: 'Output folder' }), h('dd', {}, h('span', { class: 'src' }, h('span', { class: 'src-name', title: c.output.dir, text: c.output.dir }),
        h('button', { class: 'btn btn-quiet btn-sm', type: 'button', text: 'Change…', onclick: async () => { const d = await pickFolder('Output folder').catch(() => null); if (d) { c.output.dir = d; ctx.edited('config', 'output.dir'); renderSummary(); } } })))),
    ));
}

/** "4 weights (300 to 700): a variable font and one file per style". */
function weightLine(c) {
  const stops = weightStops(c);
  const what = [c.variable.enabled ? 'a variable font' : null, c.variable.static_instances ? 'one file per style' : null].filter(Boolean).join(' and ');
  return `${stops.length} weights (${stops[0].weight} to ${stops.at(-1).weight}): ${what || 'nothing selected'}`;
}

/** "an italic of every style, leaning 12°, drawn where Italic/ has the glyph". */
function italicLine(c) {
  const how = c.italic.dir ? `drawn where ${basename(c.italic.dir) || c.italic.dir} has the glyph, slanted elsewhere` : 'slanted from the upright glyphs';
  return `an italic of ${hasMasters(c) ? 'every style' : 'the font'}, leaning ${c.italic.angle}°, ${how}`;
}

const row = (k, v, change) => h('div', { class: 'fact' }, h('dt', { text: k }), h('dd', {}, h('span', { class: 'src' }, h('span', { text: v }), h('button', { class: 'btn btn-quiet btn-sm', type: 'button', onclick: change, text: 'Change' }))));

/** Zip the last build without rebuilding (core `package_existing`); the files on disk are what is packaged. */
async function packageNow() {
  const b = state.build;
  if (b.running || !b.report) return;
  try {
    b.report = mergePackaged(b.report, await packageBuild(state.cfg));
    toast('Distribution package written', 'success');
  } catch (e) {
    const err = asError(e);
    toast(err.diagnostics[0]?.message ?? err.message, 'error', 7000);
  }
  emit('build');
}

const jumpOpts = () => ({ items: glyphItems(), onJump: (k) => { ctx.goto('glyphs'); selectGlyph(k); } });

function renderAction() {
  if (!el.action) return;
  const b = state.build;
  const warnings = warningCount();
  el.action.replaceChildren(
    h('button', { type: 'button', class: 'btn btn-primary btn-xl', id: 'build-btn', disabled: b.running, onclick: runBuild }, b.running ? 'Building…' : (b.report ? 'Build again' : 'Build font')),
    ...(b.report ? [h('button', { type: 'button', class: 'btn btn-xl', onclick: () => ctx.goto('test'), text: 'Try it in the tester' })] : []),
    ...(b.report ? [h('button', { type: 'button', class: 'btn btn-xl', id: 'package-btn', disabled: b.running, title: 'Zip the files of this build with the license, a README and checksums, without building again', onclick: packageNow, text: zipArtifacts(b.report).length ? 'Package again' : 'Package now' })] : []),
    warnings ? h('p', { class: 'hint hint-warn', role: 'status', text: `${warnings} metadata warning${warnings === 1 ? '' : 's'} above. You can still build.` }) : null);
}

/** Version used by this build and what the bump option did, in plain words. */
function bumpNote(r, bump) {
  const used = h('span', {}, 'Built with version ', h('strong', { text: r.version }), '. ');
  const next = (() => {
    switch (bump?.state) {
      case 'saved': return `The next build will use ${bump.to} (saved to ${bump.file}).`;
      case 'unsaved': return `The project now has version ${bump.to}, but it is not saved: ${bump.why}. Save the project to keep it.`;
      case 'skipped': return `The version "${bump.version}" is not of the form Major.Minor, so it was not increased.`;
      default: return 'The version is not increased automatically. Choose an option under Metadata to raise it after each successful build.';
    }
  })();
  return h('p', { class: `bump-note${bump?.state === 'unsaved' || bump?.state === 'skipped' ? ' hint-warn' : ''}`, role: 'status' }, used, next);
}

const artifactRow = (r, a) => h('li', { class: 'artifact' },
  h('span', { class: 'art-name', text: a.file_name }),
  a.italic ? chip('Italic', 'italic') : null,
  a.format ? chip(a.format.toUpperCase(), 'format') : null,
  h('span', { class: 'art-size', text: fmtBytes(a.size) }),
  h('button', { type: 'button', class: 'btn btn-quiet btn-sm', 'aria-label': `Show ${a.file_name} in ${platformFileManager()}`, onclick: () => reveal(joinPath(r.output_dir, a.file_name)).catch((e) => toast(asError(e).message, 'error')), text: `Show in ${platformFileManager()}` }));

/** The build's files: one list for an ordinary build; for a multi-weight family the variable font
 *  first, then each style with its files, then the web files, each group with its total size. */
function artifactLists(r) {
  const g = groupArtifacts(r);
  if (!g.multi) return [h('ul', { class: 'artifacts' }, r.artifacts.map((a) => artifactRow(r, a)))];
  const group = (title, size, list) => h('section', { class: 'art-group' },
    h('h4', { class: 'art-group-h' }, title, size != null ? h('span', { class: 'art-group-size', text: fmtBytes(size) }) : null),
    h('ul', { class: 'artifacts' }, list.map((a) => artifactRow(r, a))));
  const out = [];
  if (g.variable.length) out.push(group(g.hasItalic ? 'Variable fonts (all weights in one file, upright and italic)' : 'Variable font (all weights in one file)', g.variableBytes, g.variable));
  if (g.instances.length) {
    out.push(h('h4', { class: 'art-group-h art-group-top' }, 'Static styles', h('span', { class: 'art-group-size', text: fmtBytes(g.instanceBytes) })));
    for (const i of g.instances) out.push(group(`${i.name} · ${i.weight}${i.files.some((a) => a.italic) ? ' (with its italic)' : ''}`, i.files.reduce((n, a) => n + a.size, 0), i.files));
  }
  if (g.other.length) out.push(group('Web files and manifest', null, g.other));
  return out;
}

function renderDynamic() {
  if (!el.action) return;
  const b = state.build;
  renderAction();

  const pct = Math.round(b.fraction * 100);
  el.progress.hidden = !(b.running || b.report || b.error);
  if (!el.progress.hidden) {
    el.progress.replaceChildren(
      h('div', { class: 'progress', role: 'progressbar', 'aria-valuemin': 0, 'aria-valuemax': 100, 'aria-valuenow': pct, 'aria-label': 'Build progress' }, h('div', { class: 'progress-fill' })),
      h('ol', { class: 'steps' }, STAGES.map((s, i) => h('li', { class: `step${i < maxStage || (b.report && !b.error) ? ' done' : ''}${i === maxStage && b.running ? ' active' : ''}`, 'aria-current': i === maxStage && b.running ? 'step' : null }, s.label))),
      h('p', { class: 'progress-msg', role: 'status', text: b.error ? '' : b.message }));
    el.progress.querySelector('.progress-fill').style.width = `${pct}%`;
  }

  clear(el.results);
  if (b.error) {
    el.results.append(h('div', { class: 'banner banner-error', role: 'alert' }, h('strong', { text: b.error.kind === 'not-implemented' ? 'The font engine is not available in this build yet. ' : 'The build did not finish. ' }), h('span', { text: b.error.message })));
    if (b.error.diagnostics.length) el.results.append(h('h3', { text: 'What stopped it' }), diagList(b.error.diagnostics, jumpOpts()));
  }
  const r = b.report;
  if (r) {
    el.results.append(
      h('h3', { text: 'Version' }),
      bumpNote(r, b.bump),
      h('h3', { text: 'Files' }),
      h('p', { class: 'hint', text: `${r.glyph_count} glyphs${r.kerning_pairs != null ? ` and ${r.kerning_pairs} kerning pairs` : ''} written to ${r.output_dir}` }),
      ...(italicBuildLine(r) ? [h('p', { class: 'hint', role: 'status', text: italicBuildLine(r) })] : []),
      ...artifactLists(r),
      ...zipArtifacts(r).map((z) => h('p', { class: 'hint', role: 'status' }, 'Distribution package: ', h('strong', { text: z.file_name }), ` (${fmtBytes(z.size)}). Hand this one file out; it holds the fonts, web files, license, README and checksums.`)),
      h('div', { class: 'build-action' }, h('button', { type: 'button', class: 'btn', onclick: () => reveal(r.output_dir).catch((e) => toast(asError(e).message, 'error')), text: `Open output folder` })));
    el.results.append(installSection(r, b.running));
    const all = [...r.diagnostics, ...b.validation];
    const c = countBySeverity(all);
    el.results.append(
      h('h3', {}, 'Validation ', chip(`${c.error} errors`, c.error ? 'error' : 'ok'), ' ', chip(`${c.warning} warnings`, c.warning ? 'warning' : 'ok'), ' ', chip(`${c.info} notes`, 'info')),
      all.length ? diagList(all, jumpOpts()) : h('p', { class: 'empty-note', text: 'The fonts passed every structural check.' }));
  }
}
