import { expect, it } from 'vitest';
import { issueScanFeedback } from './floor-scan-feedback';
it('replaces a duplicate notice when the next line transfer is refused', async () => {
  let message = '';
  const set = (text: string) => { message = text; };
  await issueScanFeedback(set, async () => ({ data: { added: false } }));
  expect(message).toContain('Already issued');
  await expect(issueScanFeedback(set, async () => {
    expect(message).toBe('');
    throw new Error('This bundle is already issued to another line.');
  })).rejects.toThrow('another line');
  expect(message).toBe('This bundle is already issued to another line.');
});
