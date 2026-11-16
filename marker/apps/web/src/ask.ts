/** One in-app question for every factory screen (C13-22): the shell's own confirm dialog, the same look and keys as
 * the rest of the app. The browser's box is used only where no shell is running (unit tests). */
export type Ask = (text: string, yes: string) => Promise<boolean>;
let current: Ask = async text => window.confirm(text);
/** The shell installs its dialog once at start. */
export function setAsk(ask: Ask): void { current = ask; }
/** Ask a yes/no question; `yes` is the label of the button that goes ahead. */
export function ask(text: string, yes = 'Continue'): Promise<boolean> { return current(text, yes); }
