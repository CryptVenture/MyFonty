// Build view: summary, big Build button, progress by stage, results and validation.
import { state, on, emit } from './state.js';
import { h, clear, fmtBytes, joinPath, platformFileManager, chip, toast } from './ui.js';
import { STAGES } from './schema.js';
import { buildFont, validateFont, reveal, onProgress, pickFolder, asError } from './api.js';
import { diagList, countBySeverity } from './diagnostics.js';
import { selectGlyph, glyphItems } from './glyphs.js';

let ctx; // { goto(view), openSettings(id), edited() }
let root;
const el = {};
let maxStage = -1;

export function mountBuild(container, context) {
  ctx = context;
  root = container;
  on('project', () => { state.build = { running: false, stage: null, fraction: 0, message: '', report: null, error: null, validation: [] }; maxStage = -1; render(); });
  on('build', renderDynamic);
  on('cfg-changed', renderSummary);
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

export async function runBuild() {
  const b = state.build;
  if (b.running || !state.cfg) return;
  if (!state.cfg.output.formats.length) { toast('Choose at least one output format first.', 'error'); ctx.openSettings('output'); return; }
  ctx.goto('build');
  maxStage = -1;
  Object.assign(b, { running: true, stage: 'scan', fraction: 0.02, message: 'Starting…', report: null, error: null, validation: [] });
  emit('build');
  try {
    const report = await buildFont(state.cfg);
    b.report = report;
    b.fraction = 1; b.stage = 'done'; b.message = 'Done';
    // Validate the fonts we just wrote (cheap; shows problems right next to the files).
    const fonts = report.artifacts.filter((a) => a.format === 'ttf' || a.format === 'otf');
    const found = await Promise.all(fonts.map((a) => validateFont(joinPath(report.output_dir, a.file_name)).then((d) => d.map((x) => ({ ...x, file: x.file ?? a.file_name }))).catch((e) => [{ severity: 'warning', code: 'UI', message: `Could not validate ${a.file_name}: ${asError(e).message}` }])));
    b.validation = found.flat();
    emit('tester-font');
    toast(`Built ${report.family} ${report.subfamily}`, 'success');
  } catch (e) {
    b.error = asError(e);
    b.fraction = 0;
  } finally {
    b.running = false;
    emit('build');
  }
}

function render() {
  el.summary = h('section', { class: 'card-section summary', 'aria-labelledby': 'sum-h' });
  el.action = h('div', { class: 'build-action' });
  el.progress = h('section', { class: 'card-section', 'aria-label': 'Progress' });
  el.results = h('section', { class: 'results', 'aria-live': 'polite' });
  root.replaceChildren(h('div', { class: 'build-layout' },
    h('header', { class: 'panel-head' }, h('h2', { text: 'Build' }), h('p', { class: 'blurb', text: 'Write every selected format to the output folder.' })),
    el.summary, el.action, el.progress, el.results));
  renderSummary();
  renderDynamic();
}

function renderSummary() {
  if (!el.summary || !state.cfg) return;
  const c = state.cfg;
  const names = c.names;
  el.summary.replaceChildren(
    h('h3', { id: 'sum-h', text: 'This build' }),
    h('dl', { class: 'facts facts-wide' },
      row('Font', `${names.family || 'Untitled'} ${names.subfamily || ''}`.trim(), () => ctx.openSettings('names')),
      row('Formats', c.output.formats.length ? c.output.formats.map((f) => f.toUpperCase()).join(', ') : 'None selected', () => ctx.openSettings('output')),
      h('div', { class: 'fact' }, h('dt', { text: 'Output folder' }), h('dd', {}, h('span', { class: 'src' }, h('span', { class: 'src-name', title: c.output.dir, text: c.output.dir }),
        h('button', { class: 'btn btn-quiet btn-sm', type: 'button', text: 'Change…', onclick: async () => { const d = await pickFolder('Output folder').catch(() => null); if (d) { c.output.dir = d; ctx.edited('config', 'output.dir'); renderSummary(); } } })))),
    ));
}

const row = (k, v, change) => h('div', { class: 'fact' }, h('dt', { text: k }), h('dd', {}, h('span', { class: 'src' }, h('span', { text: v }), h('button', { class: 'btn btn-quiet btn-sm', type: 'button', onclick: change, text: 'Change' }))));

const jumpOpts = () => ({ items: glyphItems(), onJump: (k) => { ctx.goto('glyphs'); selectGlyph(k); } });

function renderDynamic() {
  if (!el.action) return;
  const b = state.build;
  el.action.replaceChildren(
    h('button', { type: 'button', class: 'btn btn-primary btn-xl', id: 'build-btn', disabled: b.running, onclick: runBuild }, b.running ? 'Building…' : (b.report ? 'Build again' : 'Build font')),
    ...(b.report ? [h('button', { type: 'button', class: 'btn btn-xl', onclick: () => ctx.goto('test'), text: 'Try it in the tester' })] : []));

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
      h('h3', { text: 'Files' }),
      h('p', { class: 'hint', text: `${r.glyph_count} glyphs written to ${r.output_dir}` }),
      h('ul', { class: 'artifacts' }, r.artifacts.map((a) => h('li', { class: 'artifact' },
        h('span', { class: 'art-name', text: a.file_name }),
        a.format ? chip(a.format.toUpperCase(), 'format') : null,
        h('span', { class: 'art-size', text: fmtBytes(a.size) }),
        h('button', { type: 'button', class: 'btn btn-quiet btn-sm', 'aria-label': `Show ${a.file_name} in ${platformFileManager()}`, onclick: () => reveal(joinPath(r.output_dir, a.file_name)).catch((e) => toast(asError(e).message, 'error')), text: `Show in ${platformFileManager()}` })))),
      h('div', { class: 'build-action' }, h('button', { type: 'button', class: 'btn', onclick: () => reveal(r.output_dir).catch((e) => toast(asError(e).message, 'error')), text: `Open output folder` })));
    const all = [...r.diagnostics, ...b.validation];
    const c = countBySeverity(all);
    el.results.append(
      h('h3', {}, 'Validation ', chip(`${c.error} errors`, c.error ? 'error' : 'ok'), ' ', chip(`${c.warning} warnings`, c.warning ? 'warning' : 'ok'), ' ', chip(`${c.info} notes`, 'info')),
      all.length ? diagList(all, jumpOpts()) : h('p', { class: 'empty-note', text: 'The fonts passed every structural check.' }));
  }
}
