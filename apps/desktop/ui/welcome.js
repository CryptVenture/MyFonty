// Welcome screen: pick or drop a folder, reopen a recent project.
import { h, icon, basename, svgEl, chip } from './ui.js';
import { pathKind } from './api.js';

const KEY = 'myfonty.recent';
const MAX = 8;

/** `TOML` / `JSON` badge for a project file path (`.myfonty` is JSON). */
export const projectFormatLabel = (path) => (/\.(json|myfonty)$/i.test(path) ? 'JSON' : 'TOML');

export function recents() {
  try { return JSON.parse(localStorage.getItem(KEY)) ?? []; } catch { return []; }
}
export function remember(path, kind, name) {
  const list = recents().filter((r) => r.path !== path);
  list.unshift({ path, kind, name, at: Date.now() });
  localStorage.setItem(KEY, JSON.stringify(list.slice(0, MAX)));
}
export function forget(path) {
  localStorage.setItem(KEY, JSON.stringify(recents().filter((r) => r.path !== path)));
}

/** Drop recents whose folder or file is gone. Resolves true when something was removed. */
async function pruneMissing(list) {
  const kinds = await Promise.all(list.map((r) => pathKind(r.path).catch(() => 'unknown')));
  let removed = false;
  list.forEach((r, i) => { if (kinds[i] === 'missing') { forget(r.path); removed = true; } });
  return removed;
}

/** @param {{pickFolder, pickProject, openPath(path, kind)}} actions */
export function renderWelcome(root, actions) {
  const list = recents();
  const guide = (y, cls) => `<line class="${cls}" x1="0" x2="1000" y1="${y}" y2="${y}"/>`;
  const art = h('div', { class: 'welcome-art', 'aria-hidden': 'true' },
    svgEl(`<svg viewBox="0 0 1000 300" preserveAspectRatio="none" focusable="false">${guide(40, 'g-edge')}${guide(80, 'g-cap')}${guide(150, 'g-xh')}${guide(250, 'g-base')}${guide(290, 'g-edge')}</svg>`));

  const zone = h('div', { class: 'dropzone', id: 'dropzone' },
    art,
    h('div', { class: 'dropzone-body' },
      h('h1', { text: 'Make a font from a folder of SVGs' }),
      h('p', { class: 'lede', text: 'Drop the folder here. MyFonty reads each file name as the character it draws, sets the baseline, and builds TTF, OTF, WOFF, WOFF2 and more.' }),
      h('div', { class: 'welcome-actions' },
        h('button', { type: 'button', class: 'btn btn-primary btn-xl', id: 'choose-folder', onclick: actions.pickFolder, autofocus: true }, icon('folder'), 'Choose a folder…'),
        h('button', { type: 'button', class: 'btn btn-xl', onclick: actions.pickProject, text: 'Open a project file…' })),
      h('p', { class: 'hint', text: 'Name files U+0041.svg, A.svg, f_i.svg and so on. Dropping a project file (.toml, .json or .myfonty) also works.' })));

  const recent = h('section', { class: 'recent', 'aria-labelledby': 'recent-h' }, h('h2', { id: 'recent-h', text: 'Recent' }),
    list.length
      ? h('ul', {}, list.map((r) => h('li', {}, h('button', { type: 'button', class: 'recent-item', 'data-kind': r.kind, onclick: () => actions.openPath(r.path) },
        icon(r.kind === 'project' ? 'file' : 'folder'),
        h('span', { class: 'recent-text' }, h('span', { class: 'recent-name', text: r.name || basename(r.path) }), h('span', { class: 'recent-path', title: r.path, text: r.path })),
        r.kind === 'project' ? chip(projectFormatLabel(r.path), 'format') : null))))
      : h('p', { class: 'empty-note', text: 'Folders and project files you open appear here.' }));

  root.replaceChildren(h('div', { class: 'welcome' }, zone, recent));
  pruneMissing(list).then((removed) => { if (removed && root.isConnected && !root.hidden) renderWelcome(root, actions); });
}
