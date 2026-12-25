import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createBrowserPlatform } from './browser';
import { installDiagnostics } from './diagnostics';
import type { LogLevel, Platform } from './types';

let page: EventTarget;
let printed: { warn: unknown[][]; error: unknown[][] };
let uninstall: () => void;

beforeEach(() => {
  page = new EventTarget();
  vi.stubGlobal('window', page);
  printed = { warn: [], error: [] };
  vi.spyOn(console, 'warn').mockImplementation((...args) => void printed.warn.push(args));
  vi.spyOn(console, 'error').mockImplementation((...args) => void printed.error.push(args));
  uninstall = () => undefined;
});

afterEach(() => {
  uninstall();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function fakePlatform() {
  const lines: [LogLevel, string][] = [];
  const platform: Pick<Platform, 'log'> = {
    log: (level, message) => void lines.push([level, message]),
  };
  return { platform, lines };
}

/** The test runs outside a browser, where these event classes do not exist. */
function dispatch(type: string, details: object) {
  page.dispatchEvent(Object.assign(new Event(type), details));
}

it('forwards uncaught errors with their stack', () => {
  const { platform, lines } = fakePlatform();
  uninstall = installDiagnostics(platform);
  const error = new Error('unreachable');
  dispatch('error', { error, message: 'unreachable' });
  expect(lines).toEqual([['error', `Uncaught: ${error.stack}`]]);
  expect(error.stack).toContain('Error: unreachable');
});

it('forwards the message and place when there is no error object', () => {
  const { platform, lines } = fakePlatform();
  uninstall = installDiagnostics(platform);
  dispatch('error', { error: null, message: 'Oops', filename: 'app.js', lineno: 3, colno: 7 });
  expect(lines).toEqual([['error', 'Uncaught: Oops (app.js:3:7)']]);
});

it('forwards unhandled rejections, whatever they were rejected with', () => {
  const { platform, lines } = fakePlatform();
  uninstall = installDiagnostics(platform);
  dispatch('unhandledrejection', { reason: { code: 4 } });
  dispatch('unhandledrejection', { reason: undefined });
  expect(lines).toEqual([
    ['error', 'Unhandled rejection: {"code":4}'],
    ['error', 'Unhandled rejection: undefined'],
  ]);
});

it('forwards console.warn and console.error and still prints them', () => {
  const { platform, lines } = fakePlatform();
  uninstall = installDiagnostics(platform);
  const circular: Record<string, unknown> = {};
  circular.self = circular;
  console.warn('slow frame', 48, circular);
  console.error('panicked at core/src/lib.rs:1:1');
  expect(lines).toEqual([
    ['warn', 'slow frame 48 [object Object]'],
    ['error', 'panicked at core/src/lib.rs:1:1'],
  ]);
  expect(printed.warn).toEqual([['slow frame', 48, circular]]);
  expect(printed.error).toEqual([['panicked at core/src/lib.rs:1:1']]);
});

it('prints each line once when the platform itself logs to the console', () => {
  const platform = createBrowserPlatform();
  uninstall = installDiagnostics(platform);
  console.error('from the console');
  platform.log('error', 'from the app');
  dispatch('error', { error: null, message: 'Oops', filename: 'app.js', lineno: 3, colno: 7 });
  expect(printed.error).toEqual([
    ['from the console'],
    ['from the app'],
    ['Uncaught: Oops (app.js:3:7)'],
  ]);
});

it('survives a platform that fails to log', () => {
  const { platform } = fakePlatform();
  platform.log = () => {
    throw new Error('no log');
  };
  uninstall = installDiagnostics(platform);
  expect(() => console.error('first')).not.toThrow();
  console.error('second');
  expect(printed.error).toEqual([['first'], ['second']]);
});

it('cuts very long messages', () => {
  const { platform, lines } = fakePlatform();
  uninstall = installDiagnostics(platform);
  console.warn('x'.repeat(1_000_000));
  expect(lines[0]?.[1]).toHaveLength(8000);
});

it('stops forwarding and gives the console back when uninstalled', () => {
  const { platform, lines } = fakePlatform();
  const { warn, error } = console;
  installDiagnostics(platform)();
  expect(console.warn).toBe(warn);
  expect(console.error).toBe(error);
  console.error('after');
  dispatch('error', { error: new Error('after'), message: 'after' });
  dispatch('unhandledrejection', { reason: 'after' });
  expect(lines).toEqual([]);
});
