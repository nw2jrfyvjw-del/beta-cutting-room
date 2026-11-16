/** Accessible names for form controls wrapped in a <label> (C13-30). Inside a closed <details> ("More options",
 * piece fields, splice zones) a browser can report the label's text as empty, so a screen reader or a checker heard
 * no name. Each such control gets its label's own words as aria-label; controls that already have a name keep it. */
const CONTROLS = 'input:not([type=hidden]):not([aria-label]):not([aria-labelledby]), select:not([aria-label]):not([aria-labelledby]), textarea:not([aria-label]):not([aria-labelledby])';

/** The words of a label without the words of the controls inside it (a select's options, a typed value). */
export function labelWords(label: Element): string {
  const copy = label.cloneNode(true) as Element;
  copy.querySelectorAll('input, select, textarea, button, svg, [aria-hidden=true]').forEach(e => e.remove());
  return (copy.textContent ?? '').replace(/\s+/g, ' ').trim();
}
/** Name every unnamed control under `root` that sits inside a label. Returns how many were named. */
export function nameControls(root: ParentNode): number {
  let named = 0;
  root.querySelectorAll<HTMLElement>(CONTROLS).forEach(control => {
    const label = control.closest('label');
    if (!label) return;
    const words = labelWords(label);
    if (words) { control.setAttribute('aria-label', words); named++; }
  });
  return named;
}
/** Keep naming controls as screens draw them (one pass per animation frame). */
export function watchControlNames(root: HTMLElement): void {
  let pending = 0;
  const run = () => { pending = 0; nameControls(root); };
  new MutationObserver(() => { if (!pending) pending = requestAnimationFrame(run); }).observe(root, { childList: true, subtree: true });
  run();
}
