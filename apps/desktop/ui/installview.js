// The "Install" block of the Build results: install the last build for this user, replace on
// confirmation, show where it went, uninstall. Wording and decisions are in install.js; the
// commands never receive a path (the app installs the build it made itself).
import { h, toast, modal, chip } from './ui.js';
import { installFonts, uninstallFonts, installStatus, platformInfo, reveal, asError } from './api.js';
import { diagList } from './diagnostics.js';
import {
  installLabel, showLabel, formatsAvailable, defaultFormat, hasVariableFont, loadFormat, saveFormat, formatArg,
  installPrompt, installResultText, uninstallResultText, statusText, buildKey, installContents, installContentsText,
} from './install.js';

const FALLBACK_INFO = { platform: 'other', label: 'this system', computer: 'computer', file_manager: 'file manager', hint: '' };
const S = {
  info: null,       // platform_info, loaded once
  report: null,     // the current build report (replaced when packaging updates it)
  key: '',          // buildKey of the build this state belongs to
  status: null,     // install_status of that build's family
  result: null,     // last InstallOutcome
  removed: null,    // text after an uninstall
  error: null,
  busy: false,
  running: false,   // a build is running
  format: null,
  variable: false,
  box: null,
  seq: 0,
};

const storage = () => { try { return window.localStorage; } catch { return null; } };

async function loadInfo() {
  if (S.info) return;
  S.info = await platformInfo().catch(() => FALLBACK_INFO);
  paint();
}

async function refreshStatus(key) {
  const my = ++S.seq;
  const st = await installStatus().catch(() => null);
  if (my !== S.seq || S.key !== key) return;
  S.status = st;
  paint();
}

/** The Install block for `report`. Call it every time the results are drawn; `running` disables it during a build. */
export function installSection(report, running) {
  const key = buildKey(report);
  S.report = report;
  if (S.key !== key) {
    Object.assign(S, { key, status: null, result: null, removed: null, error: null, busy: false, variable: false });
    S.format = defaultFormat(formatsAvailable(report), loadFormat(storage()));
    refreshStatus(key);
  }
  S.running = !!running;
  S.box = h('section', { class: 'install-card', 'aria-labelledby': 'install-h' });
  paint();
  loadInfo();
  return S.box;
}

async function run(fn) {
  S.busy = true; S.error = null; paint();
  try { await fn(); } catch (e) { S.error = asError(e); } finally { S.busy = false; paint(); }
}

const confirmBody = (p) => h('ul', { class: 'install-lines' }, p.lines.map((l) => h('li', { text: l })));

async function doInstall() {
  const report = S.report, key = S.key;
  const format = formatArg(S.format, formatsAvailable(report));
  const variable = S.variable && hasVariableFont(report);
  await run(async () => {
    S.result = null; S.removed = null;
    let out = await installFonts(format, variable, false);
    if (out.status === 'already-installed') {
      const p = installPrompt(out);
      const ok = await modal({
        title: p.title,
        body: confirmBody(p),
        buttons: [{ label: p.cancelLabel, value: false }, { label: p.confirmLabel, value: true, primary: true }],
      });
      if (ok !== true) { toast('Nothing was changed.', 'info'); return; }
      out = await installFonts(format, variable, true);
    }
    if (S.key !== key) return;
    if (out.status === 'already-installed') throw { kind: 'other', message: 'The installed copy could not be replaced.' };
    S.result = out;
    toast(installResultText(out), 'success');
    refreshStatus(key);
  });
}

async function doUninstall() {
  const key = S.key;
  await run(async () => {
    const rep = await uninstallFonts();
    S.result = null;
    S.removed = uninstallResultText(rep);
    S.status = { installed: false };
    toast(S.removed, 'info');
    refreshStatus(key);
  });
}

const showInFileManager = (dir) => reveal(dir).catch((e) => toast(asError(e).message, 'error'));

function formatPicker(avail, off) {
  if (avail.length < 2) return avail.length ? chip(avail[0].toUpperCase(), 'format') : null;
  const sel = h('select', { 'aria-label': 'Font format to install', disabled: off, onchange: (e) => { S.format = e.target.value; saveFormat(storage(), S.format); } },
    avail.map((f) => h('option', { value: f, text: f.toUpperCase() })));
  sel.value = S.format ?? avail[0];
  return h('label', { class: 'install-format' }, 'Format ', sel);
}

function paint() {
  const box = S.box;
  if (!box || !S.report) return;
  const info = S.info ?? FALLBACK_INFO;
  const avail = formatsAvailable(S.report);
  const off = S.busy || S.running || !avail.length;
  const installed = statusText(S.status);
  const r = S.result;
  const dir = r?.destination ?? S.status?.destination ?? null;
  const contents = installContentsText(installContents(S.report, formatArg(S.format, avail), S.variable && hasVariableFont(S.report)));
  const notes = (r?.diagnostics ?? []).filter((d) => !['MF130', 'MF131', 'MF137'].includes(d.code)); // those only repeat the headline

  box.replaceChildren(
    h('h3', { id: 'install-h', text: 'Install' }),
    h('div', { class: 'build-action' },
      h('button', { type: 'button', class: 'btn', id: 'install-btn', disabled: off, onclick: doInstall, text: S.busy ? 'Working…' : installLabel(info) }),
      formatPicker(avail, off)),
    hasVariableFont(S.report)
      ? h('label', { class: 'install-variable' },
        h('input', { type: 'checkbox', checked: S.variable, disabled: off, onchange: (e) => { S.variable = e.target.checked; } }),
        ' Install the variable font (all weights in one file) instead of the separate styles')
      : null,
    contents ? h('p', { class: 'hint', text: `This installs ${contents}. The italic styles are separate styles of the family.` }) : null,
    h('p', { class: 'hint', text: 'Just for me (no administrator rights needed)' }),
    avail.length ? null : h('p', { class: 'hint hint-warn', role: 'status', text: 'Only TTF and OTF fonts can be installed. Add one of them under Output formats and build again.' }),
    S.error
      ? h('div', { class: 'banner banner-error', role: 'alert' }, h('strong', { text: 'Could not install. ' }), h('span', { text: S.error.message }),
        S.error.diagnostics.length ? diagList(S.error.diagnostics) : null)
      : null,
    h('div', { class: 'install-state', role: 'status' },
      r ? h('p', { class: 'install-result' }, chip(r.status === 'up-to-date' ? 'Up to date' : 'Installed', 'ok'), ' ', installResultText(r), r.status === 'up-to-date' && r.destination ? ` (${r.destination})` : '') : null,
      !r && installed ? h('p', { class: 'install-result' }, chip('Installed', 'ok'), ' ', installed) : null,
      S.removed ? h('p', { class: 'hint', text: S.removed }) : null,
      r?.hint ? h('p', { class: 'hint', text: r.hint }) : null),
    notes.length ? diagList(notes) : null,
    h('div', { class: 'build-action' },
      dir && (r || S.status?.installed)
        ? h('button', { type: 'button', class: 'btn btn-quiet btn-sm', onclick: () => showInFileManager(dir), text: showLabel(info) })
        : null,
      S.status?.installed || r
        ? h('button', { type: 'button', class: 'btn btn-quiet btn-sm', disabled: off, onclick: doUninstall, text: 'Uninstall' })
        : null));
}
