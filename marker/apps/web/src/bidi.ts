/** C14-70: a user's name (order, colour, roll lot) in a right-to-left script must not reorder the English sentence
 * around it ("Filled S from PO-٢٠٢٦-שלום (أزرق)."). `isolate` wraps a value in Unicode first-strong isolate marks for
 * plain text (messages); `bdi` wraps escaped HTML in <bdi>. Use them for display only, never for saved values. */
const RTL = /[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufeff]/;
export const isolate = (value: string): string => (RTL.test(value) ? `\u2068${value}\u2069` : value);
export const bdi = (escapedHtml: string): string => (RTL.test(escapedHtml) ? `<bdi>${escapedHtml}</bdi>` : escapedHtml);
