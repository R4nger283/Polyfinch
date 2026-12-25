import { describe, expect, it } from 'vitest';
import en from '../i18n/locales/en.json';
import tr from '../i18n/locales/tr.json';
import { tools, visibleTools, type ToolDefinition } from './registry';
import {
  allShortcuts,
  findByShortcut,
  formatShortcut,
  matchesShortcut,
  type KeyPress,
} from './shortcuts';

const plain = { ctrlKey: false, shiftKey: false, altKey: false, metaKey: false };
const press = (code: string, modifiers: Partial<KeyPress> = {}): KeyPress => ({
  ...plain,
  code,
  ...modifiers,
});

function fakeTool(id: string, extra: Partial<ToolDefinition>): ToolDefinition {
  return {
    id,
    command: null,
    icon: () => null,
    shortcut: null,
    i18nKey: `tool.${id}`,
    tutorialId: `tool.${id}`,
    level: 'basic',
    group: 'object',
    run: () => undefined,
    ...extra,
  };
}
const move = fakeTool('move', { shortcut: { code: 'KeyW' } });
const duplicate = fakeTool('duplicate', { shortcut: { code: 'KeyD', ctrl: true } });
const knife = fakeTool('knife', { shortcut: { code: 'KeyK' }, level: 'advanced' });
const sample = [move, duplicate, knife];

describe('shortcuts', () => {
  it('needs exactly the given modifiers', () => {
    expect(matchesShortcut({ code: 'KeyD', ctrl: true }, press('KeyD', { ctrlKey: true }))).toBe(
      true,
    );
    expect(matchesShortcut({ code: 'KeyD', ctrl: true }, press('KeyD'))).toBe(false);
    expect(matchesShortcut({ code: 'KeyW' }, press('KeyW', { shiftKey: true }))).toBe(false);
    expect(matchesShortcut({ code: 'KeyW' }, press('KeyW', { metaKey: true }))).toBe(false);
  });

  it('finds the tool, and only a visible one', () => {
    expect(findByShortcut(sample, press('KeyW'))).toBe(move);
    expect(findByShortcut(visibleTools(sample, 'basic'), press('KeyK'))).toBeUndefined();
    expect(findByShortcut(visibleTools(sample, 'advanced'), press('KeyK'))).toBe(knife);
    expect(findByShortcut(sample, press('KeyQ'))).toBeUndefined();

    const redo = fakeTool('redo', {
      shortcut: { code: 'KeyY', ctrl: true },
      otherShortcuts: [{ code: 'KeyZ', ctrl: true, shift: true }],
    });
    const second = press('KeyZ', { ctrlKey: true, shiftKey: true });
    expect(findByShortcut([...sample, redo], second)).toBe(redo);
  });

  it("shows the key as printed on the user's keyboard", () => {
    const turkish = new Map([
      ['KeyI', 'ı'],
      ['Quote', 'i'],
    ]);
    expect(formatShortcut({ code: 'KeyI' }, turkish, 'tr')).toBe('I');
    expect(formatShortcut({ code: 'Quote', ctrl: true }, turkish, 'tr')).toBe('Ctrl + İ');
    expect(formatShortcut({ code: 'KeyD', ctrl: true, shift: true }, new Map(), 'tr')).toBe(
      'Ctrl + Shift + D',
    );
    expect(formatShortcut({ code: 'Digit1' }, new Map(), 'en')).toBe('1');
    expect(formatShortcut({ code: 'Delete' }, turkish, 'tr')).toBe('Del');
  });
});

describe('tool registry', () => {
  it('has a shortcut for every tool (rule 4), if only that of the menu in which it is', () => {
    const menus = tools.flatMap(({ menu, shortcut }) => (menu && shortcut ? [menu] : []));
    const unreachable = tools.filter(({ shortcut, group }) => !shortcut && !menus.includes(group));
    expect(unreachable.map((tool) => tool.id)).toEqual([]);
  });

  const lookUp = (texts: object, path: string) =>
    path.split('.').reduce<unknown>((node, key) => (node as Record<string, unknown>)?.[key], texts);

  it('has no duplicate id, tutorialId or shortcut', () => {
    const shortcuts = tools.flatMap((tool) =>
      allShortcuts(tool).map(({ code, ctrl, shift, alt }) => [code, ctrl, shift, alt].join()),
    );
    for (const values of [tools.map((t) => t.id), tools.map((t) => t.tutorialId), shortcuts]) {
      expect(new Set(values).size).toBe(values.length);
    }
  });

  it('has a name and a description for every tool in both languages', () => {
    for (const tool of tools) {
      for (const texts of [tr, en]) {
        expect(lookUp(texts, `${tool.i18nKey}.name`), tool.id).toBeTypeOf('string');
        expect(lookUp(texts, `${tool.i18nKey}.description`), tool.id).toBeTypeOf('string');
      }
    }
  });
});
