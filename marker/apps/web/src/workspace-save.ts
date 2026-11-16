/** Durable autosave for the marker workspace (QA9-P5-06).
 *
 * - A change is saved at once (in the same moment, several renders become one write), so a reload right after a
 *   finished nest, an accepted batch result or an edit brings the new marker back. Only a drag that is still moving
 *   waits for a pause (debounce); the end of the drag saves at once.
 * - Writes go one after the other; changes made during a write are saved by one more write with the latest state.
 * - While a nest runs, its in-between layouts are not saved (the marker from before the nest stays saved).
 * - When the page is hidden the save is started; when the page goes away with a change not yet written, a synchronous
 *   rescue copy is kept (localStorage). If even that is not possible, `leave()` says so and the page shows a leave
 *   guard. The next start uses whichever copy is newer.
 * The workspace gives the storage functions; this module only decides when to call them (tested in workspace-save.test.ts). */

export type SaveStatus = 'saving' | 'saved' | 'failed';
export interface SaveTarget<T> {
  /** What to keep now, or null when there is nothing worth keeping (the plain sample): the saved copy is removed. */
  snapshot(): T | null;
  /** Durable write (IndexedDB). */
  write(value: T | null): Promise<void>;
  /** Synchronous emergency copy (localStorage) when the page goes away; true when it was kept. */
  rescue(value: T | null): boolean;
  /** Remove the emergency copy after a durable write. */
  clearRescue(): void;
  /** True while changes must not be saved yet (a nest is running). */
  blocked(): boolean;
  status(status: SaveStatus, error?: unknown): void;
}
export interface SaverOptions {
  debounceMs?: number;
  setTimer?: (fn: () => void, ms: number) => number;
  clearTimer?: (id: number) => void;
  /** Runs `fn` after the current task (coalesces several renders into one write). */
  soon?: (fn: () => void) => void;
}
export interface WorkspaceSaver {
  /** The marker changed. `drag`: a drag is still moving (wait for a pause). */
  changed(kind?: 'edit' | 'drag'): void;
  /** Write now; resolves when everything changed so far is written (or the write failed). */
  flush(): Promise<void>;
  /** A change is not yet durably written. */
  pending(): boolean;
  /** The page goes away: keep a synchronous copy of an unwritten change. Returns true when work could be lost. */
  leave(): boolean;
}

export function createWorkspaceSaver<T>(target: SaveTarget<T>, options: SaverOptions = {}): WorkspaceSaver {
  const debounce = options.debounceMs ?? 800;
  const setTimer = options.setTimer ?? ((fn, ms) => window.setTimeout(fn, ms));
  const clearTimer = options.clearTimer ?? (id => window.clearTimeout(id));
  const soon = options.soon ?? (fn => queueMicrotask(fn));
  let changes = 0, written = 0, writing: Promise<void> | null = null, timer = 0, queued = false;

  function run(): Promise<void> {
    if (writing) return writing;
    if (written >= changes) return Promise.resolve();
    if (target.blocked()) return Promise.resolve();
    const upTo = changes;
    let value: T | null;
    try { value = target.snapshot(); } catch (error) { target.status('failed', error); return Promise.resolve(); }
    let ok = false;
    writing = target.write(value).then(() => {
      ok = true;
      written = Math.max(written, upTo);
      if (written >= changes) { target.clearRescue(); target.status('saved'); }
    }, error => { target.status('failed', error); }).finally(() => {
      writing = null;
      // Changes made while writing: one more write with the latest state. A failed write is not retried in a loop;
      // the next change or flush tries again.
      if (ok && written < changes && !target.blocked() && !timer) void run();
    });
    return writing;
  }
  function changed(kind: 'edit' | 'drag' = 'edit'): void {
    if (target.blocked()) return;
    changes++;
    target.status('saving');
    if (timer) { clearTimer(timer); timer = 0; }
    if (kind === 'drag') { timer = setTimer(() => { timer = 0; void run(); }, debounce); return; }
    if (queued) return;
    queued = true;
    soon(() => { queued = false; void run(); });
  }
  async function flush(): Promise<void> {
    if (timer) { clearTimer(timer); timer = 0; }
    while (written < changes && !target.blocked()) {
      const before = written;
      await run();
      if (written === before) break; // the write failed: do not loop
    }
    if (writing) await writing;
  }
  return {
    changed, flush,
    pending: () => written < changes || !!writing,
    leave(): boolean {
      if (written >= changes && !writing) return false;
      void flush();
      let value: T | null = null;
      try { value = target.snapshot(); } catch { return true; }
      return !target.rescue(value);
    },
  };
}
