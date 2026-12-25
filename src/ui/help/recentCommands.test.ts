import { expect, it } from 'vitest';
import type { SessionEvent } from '../../session';
import { commandLine, recentCommands, rememberCommands } from './recentCommands';

const command = { name: 'object.move', params: { objects: [7], offset: [1, 2, 3] } } as const;

it('names what was done, without the values and without the steps of a movement', () => {
  const move = {
    ...command,
    params: { objects: [7], offset: [1, 2, 3] as [number, number, number] },
  };
  expect(commandLine({ kind: 'execute', command: move })).toBe('object.move');
  expect(commandLine({ kind: 'commit', command: move })).toBe('object.move');
  expect(commandLine({ kind: 'undo', command: move })).toBe('undo object.move');
  expect(commandLine({ kind: 'reset', command: null })).toBe('reset');
  expect(commandLine({ kind: 'preview', command: move })).toBeNull();
  expect(commandLine({ kind: 'cancel', command: null })).toBeNull();
});

it('keeps only the last ones', () => {
  let tell: (event: SessionEvent) => void = () => undefined;
  rememberCommands({
    subscribe(listener) {
      tell = listener;
      return () => undefined;
    },
  });
  const event = { command: null, changedObjects: [], changedMeshes: [], revision: 1 };
  tell({ ...event, kind: 'reset' });
  for (let step = 0; step < 60; step++) tell({ ...event, kind: 'undo' });
  expect(recentCommands()).toEqual(Array(40).fill('undo'));
});
