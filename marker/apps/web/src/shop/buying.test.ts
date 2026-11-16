import { expect, it, vi } from 'vitest';
import { createStore, type ShopResult } from './store';
import type { ShopContext } from './util';
vi.mock('./engines', async importOriginal => ({ ...await importOriginal<typeof import('./engines')>(),
  markerCore: async () => ({ buying_length_mm: (mm: number) => mm === 741.448884 ? 750 : 340 }),
}));
import { resultRoute } from './result';

it('checks an older buying amount before displaying or sharing it and keeps Undo unchanged', async () => {
  const store = createStore(null);
  const result: ShopResult = { flow:'photo',what:'shirt',garments:1,widthMm:1500,unit:'cm',buyMm:741.448884,
    endMm:20,lays:[],shortfall:{},stopped:false,practice:false,at:'2026-11-13',
    extras:[{label:'rib',pieces:[],buyMm:331.2,lays:[],shortfall:{}}] };
  store.change('load old result', d => ({ ...d,result }), false);
  const ctx: ShopContext = { store,go:vi.fn(),render:vi.fn(),toast:vi.fn(),esc:String };
  const view = resultRoute(ctx, []);
  expect('html' in view && view.html).toContain('Checking');
  expect('html' in view && view.html).not.toContain('0.74');
  await vi.waitFor(() => expect(store.data.result?.buyingRounded).toBe(true));
  expect(store.data.result?.buyMm).toBe(750);
  expect(store.data.result?.extras?.[0]?.buyMm).toBe(340);
  expect(store.canUndo()).toBe(false);
  store.change('restore an older undo state', d => ({ ...d,result }), false);
  resultRoute(ctx, []);
  await vi.waitFor(() => expect(store.data.result?.buyingRounded).toBe(true));
  expect(store.data.result?.buyMm).toBe(750);
});
