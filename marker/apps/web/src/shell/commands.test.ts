import { describe, expect, it } from 'vitest';
import { addCommands, ariaKeys, menuItems, runCommand, searchCommands } from './commands';
import { isWorkKey } from './autosave';

describe('command list', () => {
  let ran = '';
  addCommands([
    { id: 't.plan', label: 'Cut plan', menu: 'cutting', group: 'screens', keys: 'G then P', words: 'lays plies', run: () => { ran = 'plan'; } },
    { id: 't.rolls', label: 'Rolls', menu: 'cutting', group: 'screens', run: () => { ran = 'rolls'; } },
    { id: 't.hidden', label: 'Only on the editor', menu: 'cutting', group: 'edit', when: () => false, run: () => { ran = 'hidden'; } },
    { id: 't.off', label: 'Greyed', menu: 'cutting', group: 'edit', disabled: () => true, run: () => { ran = 'off'; } },
  ]);
  it('finds commands by label words and extra words; label starts rank first', () => {
    expect(searchCommands('plies').map(c => c.id)).toContain('t.plan');
    expect(searchCommands('rol')[0]!.id).toBe('t.rolls');
    expect(searchCommands('editor').map(c => c.id)).not.toContain('t.hidden');
  });
  it('groups menu items and leaves out commands that do not apply', () => {
    const groups = menuItems('cutting');
    expect(groups.map(g => g.map(c => c.id))).toEqual([['t.plan', 't.rolls'], ['t.off']]);
  });
  it('runs only enabled commands', async () => {
    expect(runCommand('t.off')).toBe(false);
    expect(runCommand('t.hidden')).toBe(false);
    expect(runCommand('t.rolls')).toBe(true);
    await Promise.resolve(); await Promise.resolve();
    expect(ran).toBe('rolls');
  });
  it('gives screen readers chord keys, not sequences', () => {
    expect(ariaKeys('Ctrl+K')).toBe('Control+K');
    expect(ariaKeys('G then P')).toBeUndefined();
  });
});

describe('autosave state', () => {
  it('counts work keys and ignores settings', () => {
    expect(isWorkKey('beta-cutting-room-v1')).toBe(true);
    expect(isWorkKey('beta-style-v1')).toBe(true);
    expect(isWorkKey('beta-theme')).toBe(false);
    expect(isWorkKey('beta-nav-rail-canvas')).toBe(false);
    expect(isWorkKey('beta-current-order')).toBe(false);
    expect(isWorkKey('other-app')).toBe(false);
  });
});
