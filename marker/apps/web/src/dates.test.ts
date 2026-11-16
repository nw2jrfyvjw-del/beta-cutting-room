import { describe, expect, it } from 'vitest';
import { dateText, dateTimeText, localDateTimeText, localDay, userText } from './dates';
import { PRESETS, QUALITY, qualityText } from './quality';

describe('one date format on screen (fixui11, C11-14)', () => {
  it('shows ISO dates as "26 Oct 2026" whatever the time zone, and leaves other text alone', () => {
    expect(dateText('2026-10-26')).toBe('26 Oct 2026');
    expect(dateText('2026-01-05T23:30:00Z')).toBe('5 Jan 2026');
    expect(dateText('not a date')).toBe('not a date');
    expect(dateText('')).toBe('');
    expect(dateTimeText('2026-10-26 14:05')).toBe('26 Oct 2026, 14:05');
  });
});
describe('logs in local time with a person, not UTC and "local" (int13, C13-19)', () => {
  it("shows a saved moment in this computer's time zone", () => {
    const at = new Date(2026, 10, 11, 16, 47).getTime(); // 16:47 on the wall clock, whatever the zone
    expect(localDateTimeText(at)).toBe('11 Nov 2026, 16:47');
    expect(localDay(new Date(2026, 0, 5, 23, 30).getTime())).toBe('2026-01-05');
    expect(localDateTimeText(0)).toBe('');
    expect(localDateTimeText(null)).toBe('');
  });
  it('never shows the word "local" as a user', () => {
    expect(userText('local')).toBe('This computer');
    expect(userText('')).toBe('This computer');
    expect(userText('cutting-manager')).toBe('cutting-manager');
  });
});
describe('one list of nesting quality presets (fixui11, C11-17)', () => {
  it('has the same names and times on every screen', () => {
    expect(QUALITY.map(qualityText)).toEqual(['Quick · 30 s', 'Production · 2 min', 'Overnight · 15 min']);
    expect(PRESETS).toEqual({ quick: 30, production: 120, overnight: 900 });
  });
});
