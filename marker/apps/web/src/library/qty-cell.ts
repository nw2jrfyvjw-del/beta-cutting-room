/** fix14a (C14-02): order quantity cells keep exactly what the user typed.
 *
 * A number field showed "0", so a mouse click put the caret before the 0 and "10" became "100"; the mouse wheel over a
 * focused number field stepped 20 down to 17. The cells are now text fields that take digits only (`inputmode=numeric`
 * still opens the number keypad on phones): an empty cell means 0, the whole value is selected when the cell gets
 * focus (by Tab or by the mouse), and the wheel never changes a value. The Shop's quantity fields work the same way. */

/** Digits only, at most 7 of them (9,999,999 garments): "1 200" -> "1200", "12a" -> "12", "-5" -> "5". */
export function qtyDigits(text: string): string {
  return String(text ?? '').replace(/\D+/g, '').replace(/^0+(?=\d)/, '').slice(0, 7);
}
/** The number a cell holds: empty is 0. */
export function qtyValue(text: string): number {
  const d = qtyDigits(text);
  return d ? Number(d) : 0;
}
/** What a cell shows for a saved number: empty for 0 (the placeholder shows a grey 0), else the digits. */
export function qtyShown(value: number): string {
  return Number.isFinite(value) && value > 0 ? String(Math.round(value)) : '';
}
/** The cell's HTML attributes (without value): a text field with the numeric keypad and no browser autofill. */
export const QTY_INPUT_ATTRS = 'type="text" inputmode="numeric" pattern="[0-9]*" autocomplete="off" spellcheck="false" placeholder="0"';

/** Select-on-focus for every quantity cell inside `root` (matched by `selector`), for keyboard and mouse alike, and
 * digits-only typing. A click that focuses a cell would normally put the caret where the mouse is; the mouseup after
 * that focus is cancelled so the selection stays. */
export function attachQtyCells(root: HTMLElement, selector: string): void {
  let justFocused: HTMLInputElement | null = null;
  root.addEventListener('focusin', event => {
    const input = (event.target as Element).closest<HTMLInputElement>(selector); if (!input) return;
    justFocused = input;
    input.select();
  });
  root.addEventListener('mouseup', event => {
    const input = (event.target as Element).closest<HTMLInputElement>(selector);
    if (input && input === justFocused) { event.preventDefault(); input.select(); }
    justFocused = null;
  });
  root.addEventListener('keydown', () => { justFocused = null; }, true);
  root.addEventListener('input', event => {
    const input = (event.target as Element).closest<HTMLInputElement>(selector); if (!input) return;
    const clean = qtyDigits(input.value);
    if (clean !== input.value) {
      const at = Math.max(0, (input.selectionStart ?? clean.length) - (input.value.length - clean.length));
      input.value = clean;
      try { input.setSelectionRange(at, at); } catch { /* Not a text field. */ }
    }
  }, true);
  // A text field never steps on the wheel, but a page script or an old cached build could still use a number field:
  // a wheel over a focused cell scrolls the page and never changes the value.
  root.addEventListener('wheel', event => {
    const input = (event.target as Element).closest<HTMLInputElement>(selector);
    if (input && input.type === 'number' && document.activeElement === input) input.blur();
  }, { passive: true });
}
