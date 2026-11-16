/** One way to show a date on screen (C11-14): "26 Oct 2026". It never reads as another day in another country, unlike
 * 10-11-2026. Exports, sorting and filters keep the ISO date ("2026-10-26"). */
const DAY = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' });
const TIME = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false, timeZone: 'UTC' });

/** "2026-10-26" (or a longer ISO time) -> "26 Oct 2026"; anything else is shown as it is. */
export function dateText(iso: string | null | undefined): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(String(iso ?? ''));
  if (!m) return String(iso ?? '');
  const d = new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3])));
  return Number.isNaN(d.getTime()) ? String(iso) : DAY.format(d);
}
/** int13 (C13-19): a moment saved as milliseconds, shown in this computer's own time zone: "11 Nov 2026, 16:47".
 * (A log in UTC read 11:17 when the clock on the wall said 16:47.) */
export function localDateTimeText(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms) || ms <= 0) return '';
  const d = new Date(ms), pad = (v: number) => String(v).padStart(2, '0');
  return `${dateText(`${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`)}, ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}
/** int13: the calendar day of a moment in this computer's time zone, as "2026-11-11" (for dateText and sorting). */
export function localDay(ms: number): string {
  const d = new Date(ms), pad = (v: number) => String(v).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}
/** int13 (C13-19): who did something, in words. The app without a sign-in records the user "local"; that is
 * "This computer", never the word "local". */
export function userText(user: string | null | undefined): string {
  const u = String(user ?? '').trim();
  return !u || u === 'local' ? 'This computer' : u;
}
/** "2026-10-26 14:05" -> "26 Oct 2026, 14:05". */
export function dateTimeText(iso: string): string {
  const m = /^(\d{4}-\d{2}-\d{2})[ T](\d{2}):(\d{2})/.exec(iso);
  if (!m) return dateText(iso);
  return `${dateText(m[1])}, ${TIME.format(new Date(Date.UTC(2000, 0, 1, Number(m[2]), Number(m[3]))))}`;
}
