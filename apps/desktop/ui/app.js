// MyFonty desktop UI: shell, project lifecycle, routing. Font logic lives in Rust (myfonty-core).
import { state, on, emit } from './state.js';
import * as api from './api.js';
import { h, $, icon, toast, modal, debounce, svgEl, basename } from './ui.js';
import { mountGlyphs, focusSearch } from './glyphs.js';
import { mountSettings, render as renderSettings } from './settings.js';
import { mountBuild, runBuild } from './build.js';
import { mountTester, showTester } from './tester.js';
import { renderWelcome, remember, forget } from './welcome.js';
import { allDiagnostics, countBySeverity } from './diagnostics.js';
import { previewConfig, hasMasters, weightRange, wantsAuto, autoFamilyKnown, setAutoFamily } from './weights.js';
import { italicPreviewConfig, showingItalic } from './italics.js';

// In a plain browser (no Tauri) a mock backend makes the UI inspectable.
const MOCK = !window.__TAURI__;
if (MOCK) await import('./dev/mock.js');

const VIEWS = [
  { id: 'glyphs', label: 'Glyphs', icon: 'glyphs', key: '1' },
  { id: 'settings', label: 'Settings', icon: 'settings', key: '2' },
  { id: 'build', label: 'Build', icon: 'build', key: '3' },
  { id: 'test', label: 'Test', icon: 'test', key: '4' },
];

const app = $('#app');
const main = $('#main');
const views = {};
for (const id of ['welcome', ...VIEWS.map((v) => v.id)]) {
  views[id] = h('div', { class: 'view', id: `view-${id}`, hidden: true });
  main.append(views[id]);
}

// ---- preview pipeline ---------------------------------------------------------------------------------

let previewSeq = 0;
let lastKey = '';
const previewKey = () => {
  const { input, style, metrics, features, glyphs, spacing, kerning, masters, instances, synthesis, italic } = state.cfg;
  return JSON.stringify({ input, style, metrics, features, glyphs, spacing, kerning, masters, instances, synthesis, italic });
};

/** Ask the backend which weights `auto_weights` makes (its rule, not a copy of it), then tell the views. */
async function syncAutoFamily() {
  const cfg = state.cfg;
  if (!cfg || !wantsAuto(cfg) || autoFamilyKnown(cfg)) return;
  try {
    setAutoFamily(cfg, await api.standardWeights(cfg));
    emit('cfg-changed');
  } catch { /* the preview and build report the real problem */ }
}

/** `scan: false` re-reads only the glyph outlines (used while scrubbing the weight). */
async function runPreview({ scan = true } = {}) {
  if (!state.cfg) return;
  await syncAutoFamily();
  lastKey = previewKey();
  const my = ++previewSeq;
  state.previewBusy = true;
  emit('preview-busy');
  // Weight rows that are still incomplete are left out, so the glyphs stay visible while editing; the
  // same goes for italic settings that cannot be used yet (a blank folder, an italic base font).
  const cfg = italicPreviewConfig(previewConfig(state.cfg), state.italicDefaults ?? undefined);
  if (state.previewItalic && !cfg.italic.enabled) { state.previewItalic = false; emit('italic-preview'); }
  const italic = showingItalic(cfg, state.previewItalic);
  const range = hasMasters(cfg) ? weightRange(cfg, null) : null;
  if (!range || (state.weight != null && (state.weight < range[0] || state.weight > range[1]))) state.weight = null;
  const wanted = state.weight != null && state.weight !== cfg.style.weight ? state.weight : null;
  const [p, s] = await Promise.allSettled([
    italic ? api.previewItalic(cfg, wanted) : wanted == null ? api.previewFolder(cfg) : api.previewWeight(cfg, wanted),
    scan || !state.scan ? api.scanFolder(cfg) : Promise.resolve(state.scan),
  ]);
  if (my !== previewSeq) return;
  if (p.status === 'fulfilled') { state.preview = p.value; state.previewError = null; } else state.previewError = api.asError(p.reason);
  if (s.status === 'fulfilled') { state.scan = s.value; state.scanError = null; } else state.scanError = api.asError(s.reason);
  state.previewBusy = false;
  emit('preview');
  updateRail();
}
const schedulePreview = debounce(runPreview, 350);
const schedulePreviewWeight = debounce(() => runPreview({ scan: false }), 120);

// ---- document state -----------------------------------------------------------------------------------

function title() {
  if (!state.cfg) return 'MyFonty';
  return `${state.name || 'Untitled'}${state.dirty ? ' — Edited' : ''} — MyFonty`;
}
function updateTitle() {
  const t = title();
  document.title = t;
  api.setDocumentState(t, state.dirty).catch(() => {});
  renderTopbar();
}

const ctx = {
  edited(kind, path) {
    state.dirty = true;
    if (path === 'names.family') state.name = state.cfg.names.family || state.name;
    updateTitle();
    emit('cfg-changed');
    syncAutoFamily();
    if (previewKey() !== lastKey) schedulePreview();
  },
  refreshNow: () => runPreview(),
  /** Show the italic half of the family in the Glyphs view (or the upright one). */
  setItalicPreview(on) {
    const want = !!on && !!state.cfg?.italic?.enabled;
    if (state.previewItalic === want) return;
    state.previewItalic = want;
    emit('italic-preview');
    runPreview();
  },
  /** Show the glyphs at `weight` (null = the base master); synthesized weights are computed by the backend. */
  setWeight(weight) { state.weight = weight; emit('weight'); schedulePreviewWeight(); },
  openSettings(id) { state.settingsSection = id; emit('settings-section'); setView('settings'); },
  goto: (v) => setView(v),
  runBuild: () => runBuild(),
};

async function guardUnsaved() {
  if (!state.dirty) return true;
  const choice = await modal({
    title: 'Save changes to this project?',
    body: h('p', { text: `${state.name || 'This project'} has changes that are not saved. If you continue without saving, they are lost.` }),
    buttons: [{ label: 'Cancel', value: 'cancel' }, { label: 'Don’t save', value: 'discard', danger: true }, { label: 'Save', value: 'save', primary: true }],
  });
  if (choice === 'save') return save();
  return choice === 'discard';
}

// ---- project lifecycle --------------------------------------------------------------------------------

function loadInfo(info, kind, rememberPath) {
  state.cfg = info.config;
  state.name = info.name;
  state.projectPath = info.project_path;
  state.suggestedOutput = info.project_path ? null : info.config.output.dir;
  state.dirty = false;
  state.preview = null; state.previewError = null; state.scan = null; state.scanError = null;
  state.selected = null;
  state.weight = null;
  state.previewItalic = false;
  state.settingsSection = 'names';
  remember(rememberPath, kind, info.name);
  emit('project');
  emit('preview');
  setView('glyphs');
  updateTitle();
  runPreview();
}

async function openPath(path) {
  if (!(await guardUnsaved())) return;
  try {
    const kind = await api.pathKind(path);
    if (kind === 'missing') { forget(path); toast(`${path} no longer exists.`, 'error'); renderWelcomeView(); return; }
    if (kind === 'dir') loadInfo(await api.openFolder(path), 'folder', path);
    else loadInfo(await api.loadConfigFile(path), 'project', path);
  } catch (e) {
    toast(api.asError(e).message, 'error', 7000);
  }
}

async function pickFolder() {
  const dir = await api.pickFolder('Choose the folder of SVG glyphs').catch(() => null);
  if (dir) openPath(dir, 'folder');
}
async function pickProject() {
  const f = await api.pickProjectFile().catch(() => null);
  if (f) openPath(f, 'project');
}

async function save() {
  if (!state.cfg) return true;
  if (!state.projectPath) return saveAs();
  try {
    await api.saveConfigFile(state.projectPath, state.cfg);
    state.dirty = false;
    updateTitle();
    toast('Project saved', 'success', 2200);
    return true;
  } catch (e) { toast(api.asError(e).message, 'error', 7000); return false; }
}
async function saveAs() {
  if (!state.cfg) return false;
  const path = await api.pickSaveProject(state.cfg.input.dir, state.projectPath ? basename(state.projectPath) : null).catch(() => null);
  if (!path) return false;
  try {
    await api.saveConfigFile(path, state.cfg);
    state.projectPath = path;
    state.dirty = false;
    remember(path, 'project', state.name);
    updateTitle();
    toast(`Saved ${basename(path)}`, 'success', 2200);
    return true;
  } catch (e) { toast(api.asError(e).message, 'error', 7000); return false; }
}

async function closeProject() {
  if (!state.cfg || !(await guardUnsaved())) return;
  previewSeq++;
  state.cfg = null; state.preview = null; state.dirty = false; state.name = '';
  emit('project');
  setView('welcome');
  updateTitle();
}

// ---- shell --------------------------------------------------------------------------------------------

function setView(id) {
  if (id !== 'welcome' && !state.cfg) id = 'welcome';
  state.view = id;
  app.dataset.view = id;
  for (const [k, el] of Object.entries(views)) el.hidden = k !== id;
  if (id === 'welcome') renderWelcomeView();
  if (id === 'settings') renderSettings();
  if (id === 'test') showTester();
  updateRail();
  renderTopbar();
  emit('view');
}

function renderWelcomeView() {
  renderWelcome(views.welcome, { pickFolder, pickProject, openPath });
}

function updateRail() {
  const rail = $('#rail');
  rail.hidden = !state.cfg;
  if (!state.cfg) return;
  const counts = countBySeverity(allDiagnostics());
  const badge = counts.error ? { n: counts.error, cls: 'error', label: 'errors' } : counts.warning ? { n: counts.warning, cls: 'warning', label: 'warnings' } : null;
  rail.replaceChildren(
    h('div', { class: 'brand' }, svgEl('<svg viewBox="0 0 32 32" aria-hidden="true" class="brand-mark"><rect width="32" height="32" rx="8" class="bm-tile"/><path d="M9 23V9l7 9 7-9v14" fill="none" stroke="#fff" stroke-width="3.2"/></svg>'), h('span', { class: 'brand-name', text: 'MyFonty' })),
    h('ul', { class: 'rail-list' }, VIEWS.map((v) => h('li', {}, h('button', { type: 'button', class: 'rail-btn', 'aria-current': state.view === v.id ? 'page' : null, onclick: () => setView(v.id), title: `${v.label} (${/Mac/i.test(navigator.platform) ? '⌘' : 'Ctrl+'}${v.key})` },
      icon(v.icon), h('span', { class: 'rail-label', text: v.label }),
      v.id === 'glyphs' && badge ? h('span', { class: `rail-badge rail-badge-${badge.cls}`, text: badge.n, 'aria-label': `${badge.n} ${badge.label}` }) : null,
      v.id === 'build' && state.build.running ? h('span', { class: 'rail-badge rail-badge-run', 'aria-label': 'building' }) : null)))),
    h('div', { class: 'rail-foot' }, h('button', { type: 'button', class: 'rail-btn rail-quiet', onclick: closeProject }, icon('folder'), h('span', { class: 'rail-label', text: 'Close project' }))));
}

function renderTopbar() {
  const bar = $('#topbar');
  bar.hidden = !state.cfg;
  if (!state.cfg) return;
  bar.replaceChildren(
    h('div', { class: 'proj' },
      h('h1', { class: 'proj-name', text: state.name || 'Untitled' }),
      state.dirty ? h('span', { class: 'chip chip-warning', text: 'Edited' }) : null,
      h('span', { class: 'proj-path', title: state.projectPath ?? state.cfg.input.dir, text: state.projectPath ? basename(state.projectPath) : 'Not saved yet' })),
    h('div', { class: 'top-actions' },
      h('button', { type: 'button', class: 'btn', onclick: save, disabled: !state.dirty && !!state.projectPath, text: 'Save' }),
      h('button', { type: 'button', class: 'btn btn-primary', onclick: () => runBuild(), disabled: state.build.running, text: state.build.running ? 'Building…' : 'Build' })));
}

async function shortcuts() {
  const mod = /Mac/i.test(navigator.platform) ? '⌘' : 'Ctrl+';
  const rows = [['Open folder', `${mod}⇧O`], ['Open project', `${mod}O`], ['Save', `${mod}S`], ['Build', `${mod}B`], ['Glyphs, Settings, Build, Test', `${mod}1 to ${mod}4`], ['Search glyphs', '/'], ['Move between glyphs', 'Arrow keys'], ['Edit the selected glyph', 'Enter']];
  await modal({ title: 'Keyboard shortcuts', body: h('dl', { class: 'facts facts-wide' }, rows.map(([k, v]) => h('div', { class: 'fact' }, h('dt', { text: k }), h('dd', { class: 'mono', text: v })))), buttons: [{ label: 'Close', value: 'ok', primary: true }] });
}

const MENU = {
  'open-folder': pickFolder,
  'open-project': pickProject,
  save, 'save-as': saveAs,
  'close-project': closeProject,
  'view-glyphs': () => setView('glyphs'),
  'view-settings': () => setView('settings'),
  'view-build': () => setView('build'),
  'view-test': () => setView('test'),
  'toggle-diagnostics': () => { state.diagOpen = !state.diagOpen; emit('diag-toggle'); },
  build: () => state.cfg && runBuild(),
  refresh: () => state.cfg && runPreview(),
  'reveal-output': () => state.cfg && api.reveal(state.cfg.output.dir).catch((e) => toast(api.asError(e).message, 'error')),
  'help-shortcuts': shortcuts,
};
const onMenu = (id) => MENU[id]?.();

// ---- boot ---------------------------------------------------------------------------------------------

mountGlyphs(views.glyphs, ctx);
mountSettings(views.settings, ctx);
mountBuild(views.build, ctx);
mountTester(views.test, ctx);
on('build', () => { updateRail(); renderTopbar(); });

try { state.defaults = await api.defaultConfig(); } catch (e) { toast(api.asError(e).message, 'error'); }
try { state.italicDefaults = await api.italicDefaults(); } catch { /* the schema's numbers (the core's) are used */ }

api.onMenu(onMenu);
api.onCloseRequested(async () => { if (await guardUnsaved()) api.quitApp(); });
const overlay = $('#drop-overlay');
api.onDragState(async (what, paths) => {
  overlay.hidden = what === 'leave' || what === 'drop';
  if (what === 'drop' && paths?.length) openPath(paths[0]);
});

document.addEventListener('keydown', (e) => {
  const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement?.tagName) || document.activeElement?.isContentEditable;
  if (e.key === '/' && !typing && state.view === 'glyphs') { e.preventDefault(); focusSearch(); }
  if (MOCK && (e.metaKey || e.ctrlKey)) {
    const v = VIEWS.find((x) => x.key === e.key);
    if (v) { e.preventDefault(); setView(v.id); }
    if (e.key === 's') { e.preventDefault(); save(); }
    if (e.key === 'b') { e.preventDefault(); onMenu('build'); }
  }
});

setView('welcome');
updateTitle();
window.__myfonty = { state, openPath, setView }; // handy in devtools and for the visual checks
