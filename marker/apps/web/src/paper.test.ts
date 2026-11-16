import { beforeAll, describe, expect, it } from 'vitest';
import { applyPaperCss, defaultPaper, paperMm, paperName, paperSize, setPaperSize } from './paper';

// A minimal page: one <head>, elements by id, and local storage.
beforeAll(() => {
  const byId = new Map<string, { id: string; textContent: string }>();
  const store = new Map<string, string>();
  Object.assign(globalThis, {
    localStorage: { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => { store.set(k, v); } },
    document: {
      documentElement: { dataset: {} as Record<string, string> },
      getElementById: (id: string) => byId.get(id) ?? null,
      createElement: () => ({ id: '', textContent: '' }),
      head: { append: (el: { id: string; textContent: string }) => { byId.set(el.id, el); } },
    },
  });
});

describe('C14-65 one paper size for every printout', () => {
  it('decides by the time zone first: an en-US browser in India prints on A4', () => {
    expect(defaultPaper('en-US', 'Asia/Kolkata')).toBe('a4');
    expect(defaultPaper('en-IN', 'America/Chicago')).toBe('letter');
    expect(defaultPaper('en-US', 'America/Indiana/Indianapolis')).toBe('letter');
    expect(defaultPaper('pt-BR', 'America/Sao_Paulo')).toBe('a4');
    expect(defaultPaper('en-GB', 'Europe/London')).toBe('a4');
  });
  it('uses Letter where Letter is the office paper and A4 elsewhere', () => {
    expect(defaultPaper('en-US')).toBe('letter');
    expect(defaultPaper('es-MX')).toBe('letter');
    expect(defaultPaper('en-IN')).toBe('a4');
    expect(defaultPaper('en')).toBe('a4');
    expect(defaultPaper(undefined)).toBe('a4');
  });
  it('the choice sets the print page size and the names', () => {
    setPaperSize('letter');
    expect(paperSize()).toBe('letter');
    expect((document.getElementById('paper-size') as unknown as { textContent: string }).textContent).toContain('size: letter');
    expect(paperName()).toBe('US Letter');
    expect(paperMm()).toEqual([215.9, 279.4]);
    setPaperSize('a4');
    applyPaperCss();
    expect((document.getElementById('paper-size') as unknown as { textContent: string }).textContent).toContain('size: A4');
    expect(document.documentElement.dataset.paper).toBe('a4');
  });
});
