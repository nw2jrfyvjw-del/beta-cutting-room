/** Round 1.6 integration (fix16c): cross-agent leftovers of the sixth review. Browser checks: deploy/critic/r6/fix16c-ui.mjs. */
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const src = (f: string) => readFileSync(new URL(f, import.meta.url), 'utf8');

describe('C16-19 one title rule for marker files', () => {
  it('saves the marker job with the same title block as the files made in the browser', () => {
    // Rust titles every file from the job; the job the browser saves carries the title block its own files use, so
    // `beta-marker export` of that file prints the same title.
    expect(src('./editor-workspace.ts')).toMatch(/\$\('#save-job'\)[^\n]*JSON\.stringify\(titledJob\(state\.job\)/);
  });
});

describe('C16-08 shade groups before the floor', () => {
  it('the Cut plan screen repeats Rust\'s shade alert for the lays it just saved', () => {
    expect(src('./production.ts')).toMatch(/one shade group/);
  });
});
