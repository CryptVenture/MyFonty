import test from 'node:test';
import assert from 'node:assert/strict';
import { needsOverwriteConfirm, presetFields, zipArtifacts, mergePackaged, optionById } from '../package.js';

const ofl = { id: 'ofl', license: 'OFL text', license_url: 'https://openfontlicense.org' };
const mit = { id: 'mit', license: 'MIT text', license_url: 'https://opensource.org/license/mit' };
const custom = { id: 'custom', license: '', license_url: '' };

test('empty fields are filled without asking', () => {
  assert.equal(needsOverwriteConfirm({ license: '', license_url: '' }, undefined, ofl), false);
  assert.equal(needsOverwriteConfirm({ license: '  ', license_url: '' }, undefined, ofl), false);
});

test('the previous preset may be replaced, hand-written text asks first', () => {
  assert.equal(needsOverwriteConfirm({ license: 'OFL text', license_url: 'https://openfontlicense.org' }, ofl, mit), false);
  assert.equal(needsOverwriteConfirm({ license: 'my own words', license_url: '' }, undefined, mit), true);
  assert.equal(needsOverwriteConfirm({ license: 'OFL text', license_url: 'https://mine.example' }, ofl, mit), true);
  assert.equal(needsOverwriteConfirm({ license: 'OFL text', license_url: '' }, undefined, mit), true);
});

test('custom never overwrites and the same preset is a no-op', () => {
  assert.equal(needsOverwriteConfirm({ license: 'x', license_url: 'y' }, ofl, custom), false);
  assert.equal(needsOverwriteConfirm({ license: ofl.license, license_url: ofl.license_url }, undefined, ofl), false);
  assert.equal(presetFields(custom), null);
  assert.deepEqual(presetFields(mit), { license: 'MIT text', license_url: mit.license_url });
  assert.equal(optionById([ofl, mit], 'mit'), mit);
});

test('re-packaging replaces the zip and keeps the rest', () => {
  const report = { artifacts: [{ file_name: 'a.ttf', format: 'ttf' }, { file_name: 'F-1.zip', format: null }], diagnostics: [{ code: 'MF120' }, { code: 'MF051' }] };
  const packaged = { artifacts: [{ file_name: 'F-1.zip', format: null, size: 9 }], diagnostics: [{ code: 'MF120' }] };
  const m = mergePackaged(report, packaged);
  assert.deepEqual(m.artifacts.map((a) => a.file_name), ['a.ttf', 'F-1.zip']);
  assert.equal(m.artifacts[1].size, 9);
  assert.deepEqual(m.diagnostics.map((d) => d.code), ['MF051', 'MF120']);
  assert.equal(zipArtifacts(m).length, 1);
});
