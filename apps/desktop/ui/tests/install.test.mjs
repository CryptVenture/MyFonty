import test from 'node:test';
import assert from 'node:assert/strict';
import {
  FORMAT_KEY, installLabel, showLabel, formatsAvailable, defaultFormat, hasVariableFont, loadFormat, saveFormat,
  installPrompt, installResultText, uninstallResultText, statusText, formatArg, buildKey,
} from '../install.js';

const art = (file_name, format, extra = {}) => ({ file_name, format, size: 1, ...extra });
const report = (artifacts) => ({ family: 'F', output_dir: '/o', artifacts });
const memory = () => { const m = new Map(); return { getItem: (k) => m.get(k) ?? null, setItem: (k, v) => m.set(k, v), m }; };

test('button and reveal labels follow the platform info', () => {
  assert.equal(installLabel({ computer: 'Mac' }), 'Install on this Mac');
  assert.equal(installLabel({ computer: 'PC' }), 'Install on this PC');
  assert.equal(installLabel({ computer: 'computer' }), 'Install on this computer');
  assert.equal(installLabel(null), 'Install on this computer');
  assert.equal(showLabel({ file_manager: 'Finder' }), 'Show in Finder');
  assert.equal(showLabel({ file_manager: 'File Explorer' }), 'Show in File Explorer');
  assert.equal(showLabel(undefined), 'Show in file manager');
});

test('only ttf and otf that were built are offered; ttf is the default', () => {
  const r = report([art('a.ttf', 'ttf'), art('a.woff2', 'woff2'), art('a.otf', 'otf'), art('a.css', null)]);
  assert.deepEqual(formatsAvailable(r), ['ttf', 'otf']);
  assert.deepEqual(formatsAvailable(report([art('a.woff', 'woff'), art('a.svg', 'svg')])), []);
  assert.deepEqual(formatsAvailable(report([art('a.otf', 'otf')])), ['otf']);
  assert.deepEqual(formatsAvailable(null), []);
  assert.equal(defaultFormat(['ttf', 'otf'], null), 'ttf');
  assert.equal(defaultFormat(['ttf', 'otf'], 'otf'), 'otf');
  assert.equal(defaultFormat(['ttf'], 'otf'), 'ttf', 'a remembered format that is not built is ignored');
  assert.equal(defaultFormat(['otf'], null), 'otf');
  assert.equal(defaultFormat([], 'ttf'), null);
  assert.equal(formatArg('otf', ['ttf']), null);
  assert.equal(formatArg('ttf', ['ttf']), 'ttf');
});

test('the variable choice needs a variable ttf artifact', () => {
  assert.equal(hasVariableFont(report([art('a.ttf', 'ttf')])), false);
  assert.equal(hasVariableFont(report([art('a-VF.woff2', 'woff2', { variable: true })])), false);
  assert.equal(hasVariableFont(report([art('a-VF.ttf', 'ttf', { variable: true }), art('a.ttf', 'ttf')])), true);
  assert.equal(hasVariableFont(null), false);
});

test('the format is remembered under myfonty.installFormat', () => {
  assert.equal(FORMAT_KEY, 'myfonty.installFormat');
  const s = memory();
  assert.equal(loadFormat(s), null);
  saveFormat(s, 'otf');
  assert.equal(s.m.get('myfonty.installFormat'), 'otf');
  assert.equal(loadFormat(s), 'otf');
  saveFormat(s, 'woff');
  assert.equal(loadFormat(s), 'otf', 'only ttf and otf are stored');
  s.setItem(FORMAT_KEY, '<script>');
  assert.equal(loadFormat(s), null);
  assert.equal(loadFormat(undefined), null);
  const broken = { getItem() { throw new Error('denied'); }, setItem() { throw new Error('denied'); } };
  assert.equal(loadFormat(broken), null);
  assert.doesNotThrow(() => saveFormat(broken, 'ttf'));
});

const existing = (over = {}) => ({ path: '/f/x.ttf', file_name: 'x.ttf', same_content: false, managed: true, stale: false, installed_version: '1.000', new_version: '1.010', ...over });

test('replace prompt states versions, identical files, stale files and the folder', () => {
  const p = installPrompt({
    family: 'My Font', destination: '/Users/me/Library/Fonts', summary: 'ignored',
    files: [existing(), existing({ file_name: 'y.ttf', same_content: true }), existing({ file_name: 'old.ttf', stale: true, new_version: null })],
  });
  assert.equal(p.confirmLabel, 'Replace installed copy');
  assert.equal(p.cancelLabel, 'Cancel');
  assert.match(p.title, /My Font/);
  const text = p.lines.join('\n');
  assert.match(text, /installed version 1\.000, new version 1\.010/i);
  assert.match(text, /y\.ttf: identical copy already installed/);
  assert.match(text, /1 older file of this family will be removed/);
  assert.match(text, /\/Users\/me\/Library\/Fonts/);
});

test('replace prompt handles same version, unknown versions and plural stale files', () => {
  let t = installPrompt({ family: 'F', destination: '/d', files: [existing({ installed_version: '1.0', new_version: '1.0' })] }).lines.join('\n');
  assert.match(t, /same version \(1\.0\), but its content differs/);
  t = installPrompt({ family: 'F', destination: '/d', files: [existing({ installed_version: null, new_version: null })] }).lines.join('\n');
  assert.match(t, /differs from the new one/);
  t = installPrompt({ family: 'F', destination: '/d', files: [existing({ stale: true }), existing({ stale: true, file_name: 'z.ttf' })] }).lines.join('\n');
  assert.match(t, /2 older files .* will be removed/);
  assert.doesNotMatch(t, /installed version/i, 'stale files are not a version comparison');
  const many = installPrompt({ family: 'F', files: ['a', 'b', 'c', 'd'].map((n) => existing({ file_name: `${n}.ttf`, same_content: true })) });
  assert.match(many.lines.join('\n'), /4 files: identical copy already installed/);
  assert.doesNotThrow(() => installPrompt(null));
});

test('result lines', () => {
  const files = [{}, {}, {}];
  assert.equal(installResultText({ status: 'installed', destination: '/Users/me/Library/Fonts', files }), 'Installed 3 fonts to /Users/me/Library/Fonts');
  assert.equal(installResultText({ status: 'installed', destination: '/d', files: [{}] }), 'Installed 1 font to /d');
  assert.equal(installResultText({ status: 'up-to-date', destination: '/d', files }), 'Already up to date');
  assert.equal(uninstallResultText({ entries: [{ installed: true, removed: ['a', 'b'] }] }), 'Removed 2 fonts from this computer.');
  assert.match(uninstallResultText({ entries: [{ installed: false, removed: [] }] }), /Nothing was installed by MyFonty/);
  assert.equal(statusText({ installed: false }), null);
  assert.equal(statusText({ installed: true, version: '1.010', destination: '/d', files: ['a'] }), 'Installed (version 1.010): 1 font in /d');
});

test('build identity ignores zip entries but follows the fonts', () => {
  const fonts = [art('a.ttf', 'ttf', { sha256: 'x' })];
  const a = report(fonts);
  const zipped = { ...a, artifacts: [...fonts, art('a.zip', null)] };
  assert.equal(buildKey(a), buildKey(zipped));
  assert.notEqual(buildKey(a), buildKey(report([art('a.ttf', 'ttf', { sha256: 'y' })])));
  assert.equal(buildKey(null), '');
});
