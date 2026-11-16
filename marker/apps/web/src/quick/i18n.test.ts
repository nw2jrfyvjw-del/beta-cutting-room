import { describe, expect, it } from 'vitest';
import en from './locales/en.json';
import { pieceName, sizeName, t, warningText } from './i18n';

describe('quick strings', () => {
  it('uses English plural rules for one and several detected pieces', () => {
    expect(t('photo_found', { n: 1 })).toBe('1 piece found');
    expect(t('photo_found', { n: 0 })).toBe('0 pieces found');
    expect(t('photo_found', { n: 5 })).toBe('5 pieces found');
  });
  it('has no empty string', () => {
    for (const [key, text] of Object.entries(en)) expect(text.trim(), key).not.toBe('');
  });
  it('fills placeholders and falls back to the engine message for unknown warnings', () => {
    expect(t('photo_found', { n: 3 })).toBe('3 pieces found');
    expect(warningText('tilt', '').fix).toContain('flat');
    expect(warningText('new_code', 'Engine says hello')).toEqual({ title: 'Engine says hello', fix: 'Check the photo and try again.' });
    expect(pieceName('skirt')).toBe('Skirt');
    expect(pieceName('gusset')).toBe('Gusset');
    expect(sizeName('FREE')).toBe('Free size');
  });
});
