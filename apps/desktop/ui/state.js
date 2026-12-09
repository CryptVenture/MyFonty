// One mutable state object plus topic-based notifications. No framework.
export const state = {
  defaults: null,        // Config from the backend (used only for "reset to default")
  cfg: null,             // Config exactly as the model defines it (sent back verbatim)
  name: '',
  suggestedOutput: null, // default output folder nobody chose yet (a bare folder project); null once chosen or saved
  projectPath: null,     // project file (.toml / .json / .myfonty) or null for an unsaved folder project
  dirty: false,
  view: 'welcome',       // welcome | glyphs | settings | build | test
  settingsSection: 'names',

  weight: null,          // weight shown by the scrubber (null = the base master); only used with extra weights
  previewItalic: false,  // the Glyphs view shows the italic half of the family (only with italic.enabled)
  italicDefaults: null,  // { angle, min_angle, max_angle } from the backend (core)
  preview: null,         // Preview from core::preview
  previewError: null,
  previewBusy: false,
  scan: null,            // ScanView
  scanError: null,

  selected: null,        // glyph key (preview glyph name or ignored-file stem)
  filter: { query: '', kind: 'all' },
  diagOpen: true,

  advice: [],            // metadata review (Diagnostic[]) from core::metadata_advice
  build: { running: false, stage: null, fraction: 0, message: '', report: null, error: null, validation: [], bump: null },
  tester: { text: null, size: 72 },
  spacingText: null,     // sample string of the spacing strip (persisted in localStorage by spacing.js)
};

const subs = new Map();
export function on(topic, fn) {
  if (!subs.has(topic)) subs.set(topic, new Set());
  subs.get(topic).add(fn);
  return () => subs.get(topic).delete(fn);
}
export function emit(topic) {
  for (const fn of subs.get(topic) ?? []) fn();
}

export const getPath = (obj, path) => path.split('.').reduce((o, k) => (o == null ? o : o[k]), obj);
export function setPath(obj, path, value) {
  const keys = path.split('.');
  const last = keys.pop();
  const target = keys.reduce((o, k) => o[k], obj);
  target[last] = value;
}
