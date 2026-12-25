import { describe, expect, it, vi } from 'vitest';
import type { FileRef, RecentFile, RecoveryEntry } from '../../platform';
import {
  answersFrom,
  lessonStart,
  lessonToOffer,
  offerStartScreen,
  recentToOffer,
  settingsFrom,
  startFacts,
  startScreen,
  type LessonCard,
  type StartFacts,
  type StartScreen,
} from './startScreen';

const free: StartFacts = { introduced: true, showWelcome: true, isBusy: false, hasWork: false };
const file: FileRef = { id: 'chair', name: 'chair.polyfinch', path: 'C:\\chair.polyfinch' };

describe('which screen comes at the start', () => {
  it('asks the questions first, and only until they were answered or skipped', () => {
    expect(startScreen({ ...free, introduced: false })).toBe('firstStart');
    expect(startScreen(free)).toBe('welcome');
  });

  it('respects "do not show at start", but still asks somebody who was never asked', () => {
    expect(startScreen({ ...free, showWelcome: false })).toBe('none');
    expect(startScreen({ ...free, showWelcome: false, introduced: false })).toBe('firstStart');
  });

  it('waits behind another window', () => {
    expect(startScreen({ ...free, isBusy: true })).toBe('wait');
    expect(startScreen({ ...free, isBusy: true, introduced: false })).toBe('wait');
  });

  it('stays away from somebody who has a model already', () => {
    expect(startScreen({ ...free, hasWork: true })).toBe('none');
    expect(startScreen({ ...free, hasWork: true, isBusy: true })).toBe('none');
    expect(startScreen({ ...free, hasWork: true, introduced: false })).toBe('none');
  });
});

describe('the facts', () => {
  const entry: RecoveryEntry = {
    ...{ id: '1', name: 'Chair', file: null, savedAt: 0, hasAutosave: false },
  };
  const state = {
    settings: { introduced: true, showWelcome: true },
    dialog: null,
    unsavedQuestion: null,
    fatal: null,
    recoverable: [],
    project: { name: 'Untitled', file: null, modified: false },
  };

  it('finds nothing in the way of an untouched document', () => {
    expect(startFacts(state, false)).toEqual(free);
  });

  it('counts every window, and unsaved work that is still being brought back', () => {
    expect(startFacts({ ...state, dialog: 'recovery' }, false).isBusy).toBe(true);
    expect(startFacts({ ...state, unsavedQuestion: () => undefined }, false).isBusy).toBe(true);
    expect(startFacts({ ...state, recoverable: [entry] }, false).isBusy).toBe(true);
  });

  it('knows a model by its file, its changes, or a file that is on its way', () => {
    const { project } = state;
    expect(startFacts({ ...state, project: { ...project, file } }, false).hasWork).toBe(true);
    expect(startFacts({ ...state, project: { ...project, modified: true } }, false).hasWork).toBe(
      true,
    );
    expect(startFacts(state, true).hasWork).toBe(true);
  });
});

describe('offering the screen', () => {
  function offer(first: StartFacts) {
    let facts = first;
    const listeners = new Set<() => void>();
    const open = vi.fn<(screen: StartScreen) => void>();
    offerStartScreen({
      facts: () => facts,
      subscribe(listener) {
        listeners.add(listener);
        return () => void listeners.delete(listener);
      },
      open,
    });
    return {
      open,
      listeners,
      change: (next: Partial<StartFacts>) => {
        facts = { ...facts, ...next };
        for (const listener of [...listeners]) listener();
      },
    };
  }

  it('opens at once when nothing is in the way, and never again', () => {
    const { open, listeners, change } = offer(free);
    expect(open.mock.calls).toEqual([['welcome']]);
    expect(listeners.size).toBe(0);
    change({ showWelcome: true });
    expect(open).toHaveBeenCalledTimes(1);
  });

  it('comes after unsaved work was thrown away', () => {
    const { open, listeners, change } = offer({ ...free, isBusy: true, introduced: false });
    expect(open).not.toHaveBeenCalled();
    change({ isBusy: false });
    expect(open.mock.calls).toEqual([['firstStart']]);
    expect(listeners.size).toBe(0);
  });

  it('does not come after unsaved work was brought back', () => {
    const { open, listeners, change } = offer({ ...free, isBusy: true });
    change({ hasWork: true });
    change({ isBusy: false, hasWork: false });
    expect(open).not.toHaveBeenCalled();
    expect(listeners.size).toBe(0);
  });

  it('opens only once when opening it changes the facts itself', () => {
    const listeners = new Set<() => void>();
    const tell = () => {
      for (const listener of [...listeners]) listener();
    };
    const facts = { ...free, isBusy: true };
    const open = vi.fn(tell);
    offerStartScreen({
      facts: () => facts,
      subscribe(listener) {
        listeners.add(listener);
        return () => void listeners.delete(listener);
      },
      open,
    });
    facts.isBusy = false;
    tell();
    expect(open).toHaveBeenCalledTimes(1);
  });
});

describe('the answers', () => {
  it('turn into settings', () => {
    expect(settingsFrom({ experience: 'none', navigation: 'mouse' })).toEqual({
      ...{ level: 'basic', navigation: 'mouse' },
    });
    expect(settingsFrom({ experience: 'some', navigation: 'touchpad' })).toEqual({
      ...{ level: 'advanced', navigation: 'touchpad' },
    });
  });

  it('begin with what is set, so that going on without a change changes nothing', () => {
    for (const level of ['basic', 'advanced'] as const) {
      for (const navigation of ['mouse', 'touchpad'] as const) {
        expect(settingsFrom(answersFrom({ level, navigation }))).toEqual({ level, navigation });
      }
    }
  });
});

describe('the lesson that stands out', () => {
  const lesson = (id: string): LessonCard => ({
    ...{ id, title: { tr: id, en: id }, summary: { tr: '', en: '' }, minutes: 5 },
  });
  const [look, table, cup] = [lesson('look'), lesson('table'), lesson('cup')];
  const lessons = [look, table, cup];

  it('is the first one for a beginner', () => {
    const offer = lessonToOffer(lessons, { completed: [], current: null });
    expect(offer).toEqual({ lesson: look, reason: 'first' });
  });

  it('is the next open one, also when somebody jumped ahead', () => {
    expect(lessonToOffer(lessons, { completed: ['look'], current: null })).toEqual({
      ...{ lesson: table, reason: 'next' },
    });
    expect(lessonToOffer(lessons, { completed: ['cup', 'look'], current: null })).toEqual({
      ...{ lesson: table, reason: 'next' },
    });
  });

  it('is one that was left half way, unless it was finished before', () => {
    const current = { lesson: 'cup' };
    expect(lessonToOffer(lessons, { completed: ['look'], current })).toEqual({
      ...{ lesson: cup, reason: 'resume' },
    });
    expect(lessonToOffer(lessons, { completed: ['look', 'cup'], current })?.lesson).toBe(table);
  });

  it('does not exist without lessons or after the last one', () => {
    expect(lessonToOffer([], { completed: [], current: null })).toBeNull();
    const completed = ['look', 'table', 'cup'];
    expect(lessonToOffer(lessons, { completed, current: null })).toBeNull();
  });

  it('ignores progress in lessons that this version does not have', () => {
    const progress = { completed: ['old'], current: { lesson: 'older' } };
    expect(lessonToOffer(lessons, progress)).toEqual({ lesson: look, reason: 'first' });
  });

  it('goes on where it was left', () => {
    const progress = { completed: [], current: { lesson: 'cup' } };
    expect(lessonStart('cup', progress)).toBe('whereLeft');
    expect(lessonStart('look', progress)).toBe('beginning');
  });
});

describe('recent files', () => {
  const recent = (id: string, state: RecentFile['state']): RecentFile => ({
    ...{ file: { ...file, id }, openedAt: 0, state },
  });

  it('are the newest few that can still be opened', () => {
    const files = [
      recent('gone', 'missing'),
      recent('slow', 'unknown'),
      ...['1', '2', '3', '4'].map((id) => recent(id, 'available')),
    ];
    expect(recentToOffer(files).map((entry) => entry.file.id)).toEqual(['slow', '1', '2', '3']);
    expect(recentToOffer([recent('gone', 'missing')])).toEqual([]);
  });
});
