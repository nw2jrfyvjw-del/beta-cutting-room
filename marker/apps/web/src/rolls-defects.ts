import type { RollDefect } from '@beta/marker-wasm';

/** fix13a (C13-04): how the floor treats a flaw. Rust decides; these are the words the Rolls screen shows. */
export type DefectAction = 'ignore' | 'cut_out' | 'cut_around';
export interface DefectDecision { by: string; date: string; note?: string }
export type Flaw = RollDefect & { decision?: DefectDecision | null };

export const DECISIONS: { value: DefectAction; label: string }[] = [
  { value: 'cut_out', label: 'Cut it out at spreading (the pass skips it)' },
  { value: 'ignore', label: 'Accept it in the cloth (buyer allows it)' },
];

/** "Cut out at spreading" / "Accepted by R. Shah, 11 Nov 2026: buyer allows 1-point slubs". */
export function decisionText(d: Flaw, dateText: (iso: string) => string = s => s): string {
  const what = d.action === 'ignore' ? 'Accepted in the cloth' : 'Cut out at spreading';
  if (!d.decision) return d.action === 'ignore' ? what : `${what} (not decided yet)`;
  return `${what} · ${d.decision.by}, ${dateText(d.decision.date)}${d.decision.note ? `: ${d.decision.note}` : ''}`;
}

/** The next free observation ID on a roll (D1, D2...), as Rust gives it. */
export function nextDefectId(defects: readonly { id: string }[]): string {
  for (let n = defects.length + 1; ; n++) if (!defects.some(d => d.id === `D${n}`)) return `D${n}`;
}

/** fix13a (C13-09): observations typed one after another are saved one at a time, in order; none is dropped.
 * `save` writes one entry (Rust appends it); `report` hears the count left and each result. */
export class SaveQueue<T> {
  private items: T[] = [];
  private running = false;
  saved = 0;
  constructor(private save: (item: T) => Promise<string>, private report: (state: { waiting: number; done?: string; error?: string; item?: T }) => void) {}
  get waiting(): number { return this.items.length + (this.running ? 1 : 0); }
  push(item: T): void {
    this.items.push(item);
    this.report({ waiting: this.waiting });
    void this.drain();
  }
  /** Resolves when every queued entry is written (or refused with a message). */
  async idle(): Promise<void> { while (this.running || this.items.length) await new Promise(r => setTimeout(r, 20)); }
  private async drain(): Promise<void> {
    if (this.running) return;
    this.running = true;
    try {
      while (this.items.length) {
        const item = this.items.shift()!;
        try { const done = await this.save(item); this.saved++; this.report({ waiting: this.items.length, done, item }); }
        catch (e) { this.report({ waiting: this.items.length, error: e instanceof Error ? e.message : String(e), item }); }
      }
    } finally { this.running = false; }
  }
}
