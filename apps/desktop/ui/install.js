// Pure helpers of the Install feature (no DOM, no Tauri): wording, the replace prompt, which
// formats can be offered. Unit-tested in ui/tests/install.test.mjs; the DOM lives in installview.js.
// All strings are plain text: callers put them in text nodes, never in innerHTML.

export const FORMAT_KEY = 'myfonty.installFormat';
const INSTALLABLE = ['ttf', 'otf'];

const plural = (n, one, many) => `${n} ${n === 1 ? one : many}`;

/** "Install on this Mac" / "... PC" / "... computer" from `platform_info`. */
export function installLabel(info) {
  return `Install on this ${info?.computer || 'computer'}`;
}

/** "Show in Finder" / "Show in File Explorer" / "Show in Files". */
export function showLabel(info) {
  return `Show in ${info?.file_manager || 'file manager'}`;
}

/** Fonts the user can pick from: only ttf/otf files this build really wrote, ttf first. */
export function formatsAvailable(report) {
  const have = new Set((report?.artifacts ?? []).map((a) => a.format));
  return INSTALLABLE.filter((f) => have.has(f));
}

/** The remembered format when it is still offered, else ttf, else the first one offered, else null. */
export function defaultFormat(available, remembered) {
  if (remembered && available.includes(remembered)) return remembered;
  if (available.includes('ttf')) return 'ttf';
  return available[0] ?? null;
}

/**
 * What installing `report` puts on the computer, as the Install block describes it: one font per
 * style (TTF preferred), the italic styles counted apart. `format` is the chosen format or null, and
 * `variable` the "variable font instead" choice. The real selection is core's; this only words it.
 */
export function installContents(report, format, variable) {
  const arts = (report?.artifacts ?? []).filter((a) => INSTALLABLE.includes(a.format) && !!a.variable === !!variable && (!format || a.format === format));
  const styles = new Map();
  for (const a of arts) {
    const key = `${a.italic ? 1 : 0}|${a.instance ?? ''}|${a.weight ?? ''}`;
    const cur = styles.get(key);
    if (!cur || (a.format === 'ttf' && cur.format !== 'ttf')) styles.set(key, a);
  }
  const list = [...styles.values()];
  const italic = list.filter((a) => a.italic).length;
  return { total: list.length, italic, upright: list.length - italic };
}

/** "6 fonts: 3 upright and 3 italic", or '' when the build has no italic (nothing to point out). */
export function installContentsText(c) {
  if (!c?.italic) return '';
  const what = c.total === 1 ? 'font' : 'fonts';
  return `${c.total} ${what}: ${c.upright} upright and ${c.italic} italic`;
}

/** The "install the variable font" choice exists only when the build wrote a variable ttf. */
export function hasVariableFont(report) {
  return (report?.artifacts ?? []).some((a) => a.variable === true && a.format === 'ttf');
}

export function loadFormat(storage) {
  try {
    const v = storage?.getItem(FORMAT_KEY);
    return INSTALLABLE.includes(v) ? v : null;
  } catch { return null; }
}

export function saveFormat(storage, format) {
  try {
    if (INSTALLABLE.includes(format)) storage?.setItem(FORMAT_KEY, format);
  } catch { /* private mode / disabled storage: the choice just is not remembered */ }
}

/** "installed version 1.000, new version 1.010" from the structured conflict (null when unknown). */
function versionLine(files) {
  const differing = files.filter((f) => !f.same_content && !f.stale);
  const pair = differing.find((f) => f.installed_version && f.new_version);
  if (pair) {
    return pair.installed_version === pair.new_version
      ? `The installed copy has the same version (${pair.new_version}), but its content differs.`
      : `Installed version ${pair.installed_version}, new version ${pair.new_version}.`;
  }
  return differing.length ? 'The installed copy differs from the new one.' : null;
}

/**
 * What to ask before an installed copy is replaced, built from core's structured `Conflict`.
 * Returns `{ title, lines[], confirmLabel, cancelLabel }`.
 */
export function installPrompt(conflict) {
  const files = conflict?.files ?? [];
  const family = conflict?.family || 'This font';
  const lines = [`${family} is already installed.`];
  const version = versionLine(files);
  if (version) lines.push(version);

  const same = files.filter((f) => f.same_content);
  if (same.length) {
    const names = same.length <= 3 ? same.map((f) => f.file_name).join(', ') : plural(same.length, 'file', 'files');
    lines.push(`${names}: identical copy already installed (it stays as it is).`);
  }
  const stale = files.filter((f) => f.stale);
  if (stale.length) {
    lines.push(`${plural(stale.length, 'older file', 'older files')} of this family will be removed: ${stale.map((f) => f.file_name).join(', ')}.`);
  }
  if (conflict?.destination) lines.push(`Folder: ${conflict.destination}`);
  return {
    title: `Replace the installed ${family}?`,
    lines,
    confirmLabel: 'Replace installed copy',
    cancelLabel: 'Cancel',
  };
}

/** "Installed 4 fonts to /folder" / "Already up to date". Takes core's `InstallOutcome`. */
export function installResultText(outcome) {
  if (outcome?.status === 'up-to-date') return 'Already up to date';
  const n = outcome?.files?.length ?? 0;
  return `Installed ${plural(n, 'font', 'fonts')} to ${outcome?.destination ?? ''}`.trim();
}

/** Result of `uninstall_fonts` (core's `UninstallReport`) in plain words. */
export function uninstallResultText(report) {
  const entries = report?.entries ?? [];
  const removed = entries.reduce((n, e) => n + (e.removed?.length ?? 0), 0);
  if (!entries.some((e) => e.installed)) return 'Nothing was installed by MyFonty, so nothing was removed.';
  return `Removed ${plural(removed, 'font', 'fonts')} from this computer.`;
}

/** What the "Installed" line says, from `install_status` (null when not installed). */
export function statusText(status) {
  if (!status?.installed) return null;
  const n = status.files?.length ?? 0;
  const v = status.version ? ` (version ${status.version})` : '';
  return `Installed${v}: ${plural(n, 'font', 'fonts')} in ${status.destination ?? 'the fonts folder'}`;
}

/** The server rejects an unknown format; the UI only ever sends one of these or null. */
export function formatArg(format, available) {
  return available.includes(format) ? format : null;
}

/** Identity of a build for the install state: the same fonts in the same folder, even when the
 *  report object is replaced (re-packaging only changes the zip entries). */
export function buildKey(report) {
  if (!report) return '';
  const fonts = (report.artifacts ?? []).filter((a) => INSTALLABLE.includes(a.format))
    .map((a) => `${a.file_name}:${a.size}:${a.sha256 ?? ''}`);
  return [report.output_dir, report.family, report.version, ...fonts].join('|');
}
