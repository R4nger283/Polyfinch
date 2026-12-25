import { CoreError } from '../../session';
import { GpuUnavailableError } from '../../viewport';

/** Matches the `error.<kind>` texts. */
export type FatalKind = 'gpu' | 'start' | 'crash' | 'unexpected';

export interface FatalProblem {
  kind: FatalKind;
  /** Untranslated, for support. */
  detail: string;
}

export function classifyProblem(error: unknown): FatalProblem {
  return { kind: kindOf(error), detail: describe(error) };
}

function kindOf(error: unknown): FatalKind {
  // Checked before the crash: a panic while loading is still a failed start.
  if (error instanceof CoreError && error.code === 'core.loadFailed') return 'start';
  if (error instanceof GpuUnavailableError) return 'gpu';
  return isCoreCrash(error) ? 'crash' : 'unexpected';
}

/**
 * A Rust panic reaches JavaScript as a RuntimeError, which the session wraps in a CoreError.
 * The core's memory cannot be trusted afterwards, so there is no way to continue.
 */
export function isCoreCrash(error: unknown): boolean {
  if (error instanceof WebAssembly.RuntimeError) return true;
  if (error instanceof CoreError && error.code === 'core.crashed') return true;
  return error instanceof Error && error.cause !== undefined && isCoreCrash(error.cause);
}

function describe(error: unknown): string {
  if (!(error instanceof Error)) return String(error);
  const cause = error.cause === undefined ? '' : `\n← ${describe(error.cause)}`;
  return `${error.name}: ${error.message}${cause}`;
}
