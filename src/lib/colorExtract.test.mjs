import test from 'node:test';
import assert from 'node:assert/strict';
import {
  normalizeAccentHex,
  getOnAccentColor,
  getAccentTextColor,
  lerpCoverPalette,
} from './colorExtract.ts';

test('normalizeAccentHex preserves neutral silver/white for monochrome covers instead of peach fallback', () => {
  for (const mono of ['#808080', '#2b2b2b', '#e5e5e5', '#121212']) {
    const out = normalizeAccentHex(mono);
    assert.notEqual(out.toLowerCase(), '#ffb1a3', `${mono} must not fall back to peach`);
    const r = parseInt(out.slice(1, 3), 16);
    const g = parseInt(out.slice(3, 5), 16);
    const b = parseInt(out.slice(5, 7), 16);
    assert.ok(Math.abs(r - g) <= 2 && Math.abs(g - b) <= 2, `${out} should remain neutral grayscale`);
    assert.equal(getOnAccentColor(out), '#0b0b0e', `${out} should have high-contrast dark foreground`);
    const textHex = getAccentTextColor(out);
    assert.notEqual(textHex.toLowerCase(), '#ffb1a3');
  }
});

test('normalizeAccentHex keeps peach fallback when explicitly passed and normalizes colored accents', () => {
  assert.equal(normalizeAccentHex('#ffb1a3'), '#ffb1a3');
  const red = normalizeAccentHex('#ff0000');
  assert.notEqual(red.toLowerCase(), '#ffb1a3');
  const r = parseInt(red.slice(1, 3), 16);
  const b = parseInt(red.slice(5, 7), 16);
  assert.ok(r > b, `Reddish accent ${red} should preserve warm hue`);
});

test('lerpCoverPalette interpolates cleanly between monochrome and colored palettes', () => {
  const a = {
    primary: '#d0d0d0',
    secondary: '#909090',
    tertiary: '#606060',
    quaternary: '#404040',
    quinary: '#b0b0b0',
  };
  const b = {
    primary: '#3b82f6',
    secondary: '#a855f7',
    tertiary: '#10b981',
    quaternary: '#ec4899',
    quinary: '#f59e0b',
  };
  assert.deepEqual(lerpCoverPalette(a, b, 0), a);
  assert.deepEqual(lerpCoverPalette(a, b, 1), b);
  const mid = lerpCoverPalette(a, b, 0.5);
  assert.notEqual(mid.primary, a.primary);
  assert.notEqual(mid.primary, b.primary);
});
