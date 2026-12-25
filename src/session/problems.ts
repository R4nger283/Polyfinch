import { CoreError } from './types';

export type ErrorReport = Pick<CoreError, 'code' | 'messageKey' | 'params'>;

/** Anything but an error report means that the core did not load or that it panicked. */
export function toCoreError(thrown: unknown, fallbackCode: string): CoreError {
  if (isErrorReport(thrown)) return new CoreError(thrown.code, thrown.messageKey, thrown.params);
  const error = new CoreError(fallbackCode, `error.${fallbackCode}`);
  error.cause = thrown;
  return error;
}

export function isErrorReport(value: unknown): value is ErrorReport {
  return typeof value === 'object' && value !== null && 'code' in value && 'messageKey' in value;
}

export function callCore<T>(call: () => T): T {
  try {
    return call();
  } catch (thrown) {
    throw toCoreError(thrown, 'core.crashed');
  }
}
