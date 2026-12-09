import test from 'node:test';
import assert from 'node:assert/strict';
import { fontStack } from '../fontstack.js';

test('quotes a plain family once', () => {
  assert.equal(fontStack('MyFonty Test 1'), '"MyFonty Test 1", sans-serif');
});

test('a family already quoted by WebKit (FontFace.family) is not quoted twice', () => {
  assert.equal(fontStack('"MyFonty Test 1"'), '"MyFonty Test 1", sans-serif');
  assert.ok(!fontStack('"MyFonty Test 1"').includes('""'));
});

test('quotes and backslashes cannot break out of the string', () => {
  assert.equal(fontStack('a"; color: red; x"'), '"a; color: red; x", sans-serif');
  assert.equal(fontStack('a\\b'), '"ab", sans-serif');
});
