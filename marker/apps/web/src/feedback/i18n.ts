import en from './locales/en.json';

/** Feedback strings, in English. Screens use keys so the wording lives in one file (`locales/en.json`). */
export type FeedbackKey = keyof typeof en;
export const feedbackText: Record<FeedbackKey, string> = en;

export function t(key: FeedbackKey): string {
  return en[key];
}

/** Elements carry `data-fb="key"` for text and `data-fb-attr="aria-label:key;title:key"` for attributes. */
export function translateFeedback(root: HTMLElement): void {
  const all = (selector: string): HTMLElement[] => [...(root.matches(selector) ? [root] : []), ...Array.from(root.querySelectorAll<HTMLElement>(selector))];
  all('[data-fb]').forEach(element => { element.textContent = t(element.dataset.fb as FeedbackKey); });
  all('[data-fb-attr]').forEach(element => {
    for (const pair of element.dataset.fbAttr!.split(';')) {
      const [attribute, key] = pair.split(':');
      if (attribute && key) element.setAttribute(attribute, t(key as FeedbackKey));
    }
  });
}
