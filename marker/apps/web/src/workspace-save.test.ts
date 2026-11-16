import { describe, expect, it } from 'vitest';
import { createWorkspaceSaver, type SaveStatus } from './workspace-save';

/** A fake workspace: `doc` is the marker on screen, `disk` the durable copy, `rescueCopy` the synchronous copy. */
function harness(options: { failWrite?: boolean; failRescue?: boolean; manualWrites?: boolean } = {}) {
  const h = {
    doc: 'demo' as string | null, disk: null as string | null, rescueCopy: null as string | null, nesting: false,
    statuses: [] as SaveStatus[], writes: 0, timers: new Map<number, () => void>(), nextTimer: 1,
    soonQueue: [] as Array<() => void>, release: [] as Array<() => void>,
  };
  const saver = createWorkspaceSaver<string>({
    snapshot: () => h.doc,
    write: value => { h.writes++; if (options.failWrite) return Promise.reject(new Error('quota')); const commit = () => { h.disk = value; }; if (options.manualWrites) return new Promise<void>(resolve => h.release.push(() => { commit(); resolve(); })); commit(); return Promise.resolve(); },
    rescue: value => { if (options.failRescue) return false; h.rescueCopy = value; return true; },
    clearRescue: () => { h.rescueCopy = null; },
    blocked: () => h.nesting,
    status: s => { h.statuses.push(s); },
  }, {
    setTimer: (fn) => { const id = h.nextTimer++; h.timers.set(id, fn); return id; },
    clearTimer: id => { h.timers.delete(id); },
    soon: fn => { h.soonQueue.push(fn); },
  });
  const tick = async () => { while (h.soonQueue.length) h.soonQueue.shift()!(); for (let i = 0; i < 5; i++) await Promise.resolve(); };
  const fireTimers = async () => { const fns = [...h.timers.values()]; h.timers.clear(); fns.forEach(fn => fn()); await tick(); };
  return { h, saver, tick, fireTimers };
}

describe('marker workspace autosave (QA9-P5-06)', () => {
  it('saves a finished nest at once, without waiting for a timer', async () => {
    const { h, saver, tick } = harness();
    h.nesting = true; h.doc = 'layout during the nest';
    saver.changed(); // streamed layouts while nesting are not saved
    await tick(); expect(h.disk).toBeNull();
    h.nesting = false; h.doc = 'finished 500-piece marker';
    saver.changed();
    await tick();
    expect(h.disk).toBe('finished 500-piece marker');
    expect(h.timers.size).toBe(0);
    expect(h.statuses.at(-1)).toBe('saved');
    expect(saver.pending()).toBe(false);
  });

  it('coalesces several renders of one action into one write', async () => {
    const { h, saver, tick } = harness();
    h.doc = 'edit'; saver.changed(); saver.changed(); saver.changed();
    await tick();
    expect(h.writes).toBe(1); expect(h.disk).toBe('edit');
  });

  it('waits for a pause only while a drag moves, and saves at the end of the drag', async () => {
    const { h, saver, tick, fireTimers } = harness();
    h.doc = 'drag 1'; saver.changed('drag'); h.doc = 'drag 2'; saver.changed('drag');
    await tick(); expect(h.disk).toBeNull(); expect(h.timers.size).toBe(1);
    h.doc = 'dropped'; saver.changed('edit');
    await tick(); expect(h.disk).toBe('dropped'); expect(h.timers.size).toBe(0);
    h.doc = 'drag again'; saver.changed('drag'); await fireTimers();
    expect(h.disk).toBe('drag again');
  });

  it('writes the latest state once more when it changed during a write', async () => {
    const { h, saver, tick } = harness({ manualWrites: true });
    h.doc = 'first'; saver.changed(); await tick();
    h.doc = 'second'; saver.changed(); await tick();
    expect(h.writes).toBe(1);
    h.release.shift()!(); await tick();
    expect(h.disk).toBe('first'); expect(h.writes).toBe(2);
    h.release.shift()!(); await tick();
    expect(h.disk).toBe('second'); expect(saver.pending()).toBe(false);
  });

  it('flush() resolves only when the change is on disk', async () => {
    const { h, saver } = harness();
    h.doc = 'accepted batch result'; saver.changed();
    await saver.flush();
    expect(h.disk).toBe('accepted batch result');
  });

  it('keeps a synchronous rescue copy when the page goes away during a write, and clears it after the write', async () => {
    const { h, saver, tick } = harness({ manualWrites: true });
    h.doc = 'finished marker'; saver.changed(); await tick();
    expect(saver.leave()).toBe(false); // rescue kept: no leave guard needed
    expect(h.rescueCopy).toBe('finished marker');
    h.release.splice(0).forEach(fn => fn()); await tick();
    expect(h.disk).toBe('finished marker'); expect(h.rescueCopy).toBeNull();
  });

  it('asks for the leave guard when neither the write nor the rescue copy can keep the change', async () => {
    const { h, saver, tick } = harness({ failWrite: true, failRescue: true });
    h.doc = 'big marker'; saver.changed(); await tick();
    expect(h.statuses).toContain('failed');
    expect(saver.leave()).toBe(true);
  });

  it('needs no guard and no copy when everything is saved', async () => {
    const { h, saver, tick } = harness();
    h.doc = 'saved'; saver.changed(); await tick();
    expect(saver.leave()).toBe(false); expect(h.rescueCopy).toBeNull();
  });

  it('removes the saved copy for the plain sample (snapshot null)', async () => {
    const { h, saver, tick } = harness();
    h.doc = 'work'; saver.changed(); await tick(); expect(h.disk).toBe('work');
    h.doc = null; saver.changed(); await tick(); expect(h.disk).toBeNull();
  });
});
