// Thin wrapper over the Tauri global. One function per Rust command; nothing else.
const T = () => window.__TAURI__;

/** Rust rejects with `{ kind, message, diagnostics }`; anything else is normalised to that shape. */
export function asError(e) {
  if (e && typeof e === 'object' && 'message' in e) {
    return { kind: e.kind || 'other', message: String(e.message), diagnostics: e.diagnostics || [] };
  }
  return { kind: 'other', message: String(e), diagnostics: [] };
}

const call = (cmd, args) => T().core.invoke(cmd, args).catch((e) => { throw asError(e); });

export const defaultConfig = () => call('get_default_config');
export const openFolder = (dir) => call('open_folder', { dir });
export const loadConfigFile = (path) => call('load_config_file', { path });
export const saveConfigFile = (path, config) => call('save_config_file', { path, config });
export const pathKind = (path) => call('path_kind', { path });
export const scanFolder = (config) => call('scan_folder', { config });
export const previewFolder = (config) => call('preview_folder', { config });
export const buildFont = (config) => call('build_font', { config });
export const metadataAdvice = (config) => call('metadata_advice', { config });
export const updateProjectVersion = (path, version) => call('update_project_version', { path, version });
export const validateFont = (path) => call('validate_font', { path });
export const readFontBytes = (path) => call('read_font_bytes', { path });
export const reveal = (path) => call('reveal_in_file_manager', { path });
export const pickFolder = (title, start) => call('pick_folder', { title: title ?? null, start: start ?? null });
export const pickProjectFile = () => call('pick_project_file');
export const pickSaveProject = (directory, fileName) => call('pick_save_project', { directory: directory ?? null, fileName: fileName ?? null });
export const setDocumentState = (title, dirty) => call('set_document_state', { title, dirty });
export const quitApp = () => call('quit_app');

const on = (event, cb) => T().event.listen(event, (e) => cb(e.payload));
export const onProgress = (cb) => on('progress', cb);
export const onMenu = (cb) => on('menu', cb);
export const onCloseRequested = (cb) => on('close-requested', cb);
export const onDragState = (cb) => {
  on('tauri://drag-enter', () => cb('enter'));
  on('tauri://drag-leave', () => cb('leave'));
  on('tauri://drag-drop', (p) => cb('drop', p?.paths ?? []));
};
