import { describe, expect, it } from 'vitest';
import { bdi, isolate } from './bidi';

describe('C14-70 right-to-left names in English sentences', () => {
  it('isolates only values with right-to-left letters', () => {
    expect(isolate('PO-24117')).toBe('PO-24117');
    expect(isolate('PO-٢٠٢٦-שלום')).toBe('\u2068PO-٢٠٢٦-שלום\u2069');
    expect(bdi('أزرق')).toBe('<bdi>أزرق</bdi>');
    expect(bdi('नीला')).toBe('नीला');
  });
});
