// Pure helpers for the licence drop-down and the distribution package (no DOM, unit-tested).
// The licence catalog itself (labels, name-table texts, recognition) lives in myfonty-core and
// arrives through `license_options` / `recognize_license`; nothing about licences is written here.

/** The catalog entry with this id, or undefined. */
export const optionById = (options, id) => options.find((o) => o.id === id);

/** Would filling in `next` throw away something the user wrote? True when the current text or URL
 *  is non-empty and is not exactly what the previously matched preset (`prev`, may be undefined) filled in. */
export function needsOverwriteConfirm(names, prev, next) {
  if (!next || next.id === 'custom') return false;
  const text = (names.license ?? '').trim();
  const url = (names.license_url ?? '').trim();
  const fromPreset = (v, p) => v === '' || (p !== undefined && v === p);
  const same = next.license.trim() === text && next.license_url.trim() === url;
  if (same) return false;
  return !(fromPreset(text, prev?.license.trim()) && fromPreset(url, prev?.license_url.trim()));
}

/** The licence fields a standard entry fills in (never for "custom"). */
export const presetFields = (o) => (o && o.id !== 'custom' ? { license: o.license, license_url: o.license_url } : null);

/** The zip artifacts of a build report (artifacts without a font format whose name ends in .zip). */
export const zipArtifacts = (report) => (report?.artifacts ?? []).filter((a) => !a.format && /\.zip$/i.test(a.file_name));

/** Report after re-packaging: the old zip entries are replaced by the new ones, other files kept. */
export function mergePackaged(report, packaged) {
  const zips = new Set(zipArtifacts(packaged).map((a) => a.file_name));
  const kept = report.artifacts.filter((a) => !zips.has(a.file_name));
  const fresh = packaged.artifacts.filter((a) => zips.has(a.file_name));
  const codes = new Set(packaged.diagnostics.map((d) => d.code));
  return { ...report, artifacts: [...kept, ...fresh], diagnostics: [...report.diagnostics.filter((d) => !/^MF12[0-5]$/.test(d.code) || !codes.has(d.code)), ...packaged.diagnostics] };
}

/** Plain-language choices of `package.license` (the full texts come from the backend). */
export const PACKAGE_LICENSES = [
  { value: 'auto', label: 'Use the text in the Metadata licence field' },
  { value: 'ofl', label: 'SIL Open Font License 1.1 (recommended for free fonts)' },
  { value: 'apache2', label: 'Apache 2.0' },
  { value: 'mit', label: 'MIT' },
  { value: 'cc0', label: 'CC0 / public domain' },
  { value: 'none', label: 'No licence file' },
];
