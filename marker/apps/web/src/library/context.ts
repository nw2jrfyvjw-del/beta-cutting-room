/** The order the user works on now. The header shows it; Cut plan, Rolls and the floor screens read it.
 * Kept in this browser so a reload opens the same job. A 'beta-order' event tells screens it changed. */
const KEY = 'beta-current-order';
let current: string | null = null;
try { current = localStorage.getItem(KEY); } catch { /* none */ }

export function currentOrderId(): string | null { return current; }
export function setCurrentOrder(id: string | null): void {
  if (id === current) return;
  current = id;
  try { if (id) localStorage.setItem(KEY, id); else localStorage.removeItem(KEY); } catch { /* session only */ }
  window.dispatchEvent(new CustomEvent('beta-order', { detail: id }));
}

/** fix16a (C16-05): the style open in Style and pattern (its job-database id), so New order and "Save to an order"
 * start with that style, not the newest one in the list. */
let openStyle: string | null = null;
export function currentStyleId(): string | null { return openStyle; }
export function setCurrentStyle(id: string | null): void { openStyle = id; }
