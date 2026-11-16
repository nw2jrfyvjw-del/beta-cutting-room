import { describe, expect, it } from 'vitest';
import { fileURLToPath } from 'node:url';

/** C14-21..26, C14-36, C14-55: the facts the public documents state (paths, scripts, crates, commands, versions,
 * commits, module counts, menu names) match the repository. marker/deploy/docs-claims.mjs does the checking;
 * clean-clone-check.sh also runs it on a fresh export, with the test counts. */
const script = new URL('../../../deploy/docs-claims.mjs', import.meta.url);
const root = fileURLToPath(new URL('../../../../', import.meta.url));

describe('document claims', () => {
  it('match the repository', async () => {
    const { check } = await import(/* @vite-ignore */ script.href) as { check(root: string): string[] };
    expect(check(root)).toEqual([]);
  }, 60000);
});
