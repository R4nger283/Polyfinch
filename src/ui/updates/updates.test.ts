import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { UpdateSearch, UpdateState } from '../../platform';
import { defaultSettings } from '../state/settings';
import { useUi } from '../state/store';

/** Plays the shell. */
const shell = vi.hoisted(() => {
  const state: UpdateState = { byHand: false, missed: null };
  return {
    search: (): Promise<unknown> => Promise.resolve({ kind: 'upToDate' }),
    searches: 0,
    plans: [] as string[],
    state,
  };
});

vi.mock('../../platform', () => ({
  platform: {
    updates: {
      state: () => Promise.resolve(shell.state),
      search: () => {
        shell.searches += 1;
        return shell.search();
      },
      plan: (plan: string) => {
        shell.plans.push(plan);
        return Promise.resolve();
      },
    },
  },
}));

const finds = (found: UpdateSearch) => {
  shell.search = () => Promise.resolve(found);
};
const newer: UpdateSearch = { kind: 'ready', version: '0.2.0' };
const HOUR = 60 * 60 * 1000;

beforeEach(() => {
  vi.useFakeTimers();
  // The module remembers which version it has spoken of.
  vi.resetModules();
  Object.assign(shell, { searches: 0, plans: [], state: { byHand: false, missed: null } });
  finds({ kind: 'upToDate' });
});
afterEach(() => vi.useRealTimers());

async function start(automaticUpdates = true) {
  const { useUi: ui } = await import('../state/store');
  ui.setState({ settings: { ...defaultSettings('tr'), automaticUpdates } });
  const updates = await import('./updates');
  updates.keepUpToDate();
  return { ui, ...updates };
}

describe('by itself', () => {
  it('looks after the start and every few hours, and says it once per version', async () => {
    finds(newer);
    const { ui } = await start();
    expect(shell.searches).toBe(0);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(ui.getState().notice).toEqual({ kind: 'updateReady', version: '0.2.0' });
    expect(shell.plans).toEqual(['whenClosed']);
    ui.getState().clearNotice();
    await vi.advanceTimersByTimeAsync(5 * HOUR);
    expect(shell.searches).toBe(2);
    expect(ui.getState().notice).toBeNull();
  });

  it('says it in another way when the system will ask for a password', async () => {
    finds({ ...newer, byHand: true });
    const { ui } = await start();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(ui.getState().notice).toMatchObject({ kind: 'updateReady', byHand: true });
  });

  it('says nothing without a newer version', async () => {
    finds({ kind: 'offline' });
    const { ui } = await start();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(shell.searches).toBe(1);
    expect(ui.getState().notice).toBeNull();
  });

  it('waits with the news until a window is closed', async () => {
    finds(newer);
    const { ui } = await start();
    ui.getState().openDialog('welcome');
    await vi.advanceTimersByTimeAsync(10_000);
    expect(ui.getState().notice).toBeNull();
    ui.getState().openDialog(null);
    expect(ui.getState().notice?.kind).toBe('updateReady');
  });

  it('does not look when the user wants to do that', async () => {
    await start(false);
    await vi.advanceTimersByTimeAsync(9 * HOUR);
    expect(shell.searches).toBe(0);
  });

  it('gives a downloaded version up when the user says no, also during the download', async () => {
    let finish: (found: UpdateSearch) => void = () => undefined;
    shell.search = () => new Promise<UpdateSearch>((resolve) => (finish = resolve));
    const { ui } = await start();
    await vi.advanceTimersByTimeAsync(10_000);
    const { settings, changeSettings } = ui.getState();
    expect(settings.automaticUpdates).toBe(true);
    changeSettings({ automaticUpdates: false });
    finish(newer);
    await vi.advanceTimersByTimeAsync(0);
    expect(shell.plans).toEqual(['never']);
    expect(ui.getState().update).toBeNull();
    expect(ui.getState().notice).toBeNull();
  });
});

describe('after a version that was not installed', () => {
  const missed = { version: '0.2.0', noPassword: true };

  it('says so at the start, also to those who look for versions themselves', async () => {
    shell.state = { byHand: true, missed };
    const { ui } = await start(false);
    await vi.advanceTimersByTimeAsync(3000);
    expect(ui.getState().notice).toEqual({ kind: 'updateMissed', ...missed });
    expect(ui.getState()).toMatchObject({ updatesByHand: true, update: { kind: 'missed' } });
    await vi.advanceTimersByTimeAsync(15_000);
    expect(ui.getState().notice).not.toBeNull();
    await vi.advanceTimersByTimeAsync(6000);
    expect(ui.getState().notice).toBeNull();
  });

  it('waits until the first window is closed, and offers the version again afterwards', async () => {
    shell.state = { byHand: true, missed };
    finds({ ...newer, byHand: true });
    const { ui } = await start();
    ui.getState().openDialog('welcome');
    await vi.advanceTimersByTimeAsync(11_000);
    expect(ui.getState().notice).toBeNull();
    ui.getState().openDialog(null);
    expect(ui.getState().notice?.kind).toBe('updateMissed');
    ui.getState().clearNotice();
    expect(ui.getState().notice?.kind).toBe('updateReady');
    expect(ui.getState().update?.kind).toBe('ready');
  });
});

describe('by hand', () => {
  it('gets the version although the settings say no', async () => {
    finds(newer);
    const { ui, searchUpdate } = await start(false);
    await searchUpdate();
    expect(ui.getState().update).toEqual(newer);
    expect(shell.plans).toEqual(['whenClosed']);
  });

  it('keeps what is downloaded when the line is gone later', async () => {
    finds(newer);
    const { ui, searchUpdate } = await start();
    await searchUpdate();
    finds({ kind: 'offline' });
    await searchUpdate();
    expect(ui.getState().update).toEqual(newer);
    finds({ kind: 'upToDate' });
    await searchUpdate();
    expect(ui.getState().update).toEqual({ kind: 'upToDate' });
  });
});

it('starts without knowing anything', () => {
  expect(useUi.getState().update).toBeNull();
});
