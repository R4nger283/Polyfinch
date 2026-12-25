import type { LogLevel, Platform } from './types';

/** The shell cuts at 8 KB anyway; cutting here avoids sending megabytes to it. */
const MAX_MESSAGE_LENGTH = 8000;

const FORWARDED_LEVELS = ['warn', 'error'] as const;

type ConsoleMethods = Record<
  (typeof FORWARDED_LEVELS)[number],
  (this: void, ...args: unknown[]) => void
>;

/**
 * Sends everything that goes wrong in the page to the platform log: uncaught errors,
 * unhandled promise rejections, `console.warn` and `console.error`. WASM panics
 * arrive here too, because the core's panic hook prints them with `console.error`.
 *
 * Call it once, before the core is loaded. Returns a function that undoes it.
 */
export function installDiagnostics(platform: Pick<Platform, 'log'>): () => void {
  // What is being sent right now. The browser platform logs to the console, which
  // would come straight back here and never end.
  let sending: 'nothing' | 'event' | 'console' = 'nothing';

  function send(source: 'event' | 'console', level: LogLevel, message: string) {
    sending = source;
    try {
      platform.log(level, message.slice(0, MAX_MESSAGE_LENGTH));
    } catch {
      // Diagnostics must never cause an error of their own.
    } finally {
      sending = 'nothing';
    }
  }

  const onError = (event: ErrorEvent) => {
    // Some errors carry no error object, only a message and a place.
    const detail: unknown =
      event.error ?? `${event.message} (${event.filename}:${event.lineno}:${event.colno})`;
    send('event', 'error', `Uncaught: ${describe(detail)}`);
  };
  const onRejection = (event: PromiseRejectionEvent) => {
    send('event', 'error', `Unhandled rejection: ${describe(event.reason)}`);
  };
  window.addEventListener('error', onError);
  window.addEventListener('unhandledrejection', onRejection);

  const methods: ConsoleMethods = console;
  const restoreConsole = FORWARDED_LEVELS.map((level) => {
    const original = methods[level];
    const forwarding = (...args: unknown[]) => {
      // Our own line coming back; the console already shows it.
      if (sending === 'console') return;
      original(...args);
      if (sending === 'nothing') send('console', level, args.map(describe).join(' '));
    };
    methods[level] = forwarding;
    return () => {
      // Leave it alone if someone else has wrapped the console after us.
      if (methods[level] === forwarding) methods[level] = original;
    };
  });

  return () => {
    window.removeEventListener('error', onError);
    window.removeEventListener('unhandledrejection', onRejection);
    restoreConsole.forEach((restore) => restore());
  };
}

function describe(value: unknown): string {
  if (typeof value === 'string') return value;
  // The stack already starts with the name and the message.
  if (value instanceof Error) return value.stack ?? `${value.name}: ${value.message}`;
  try {
    // JSON has no text for undefined, functions and symbols.
    return JSON.stringify(value) ?? String(value);
  } catch {
    return Object.prototype.toString.call(value);
  }
}
