/** Inline feedback for a sewing scan, including refused transfers. */
export async function issueScanFeedback(set: (message: string) => void, issue: () => Promise<{ data: { added: boolean } }>): Promise<void> {
  set('');
  try {
    const reply = await issue();
    set(reply.data.added ? 'Bundle issued. Scan the next ticket.' : 'Already issued to this line. No duplicate quantity was recorded.');
  } catch (error) {
    set(error instanceof Error ? error.message : String(error));
    throw error;
  }
}
