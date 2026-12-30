import {
  Calculator,
  checkPrint,
  convertFile,
  makeAhead,
  loosen,
  readFile,
  tighten,
} from '../../crates/core-wasm/pkg/polyfinch_core.js';
import type { ErrorReport } from './problems';

/** Bytes in, bytes out: nothing here knows a document, so it can run beside any of them. */
export interface Job {
  name:
    'tighten' | 'loosen' | 'readFile' | 'convertFile' | 'calculate' | 'checkPrint' | 'makeAhead';
  file: Uint8Array;
  /** JSON; only reading, converting and checking have some. */
  options: string;
}

/** What a worker says. The first message is about itself, the others about the last job. */
export type Answer =
  | { kind: 'ready' }
  | { kind: 'progress'; part: number }
  /** `memory` is how many bytes the core has taken so far; it never gives any back. */
  | { kind: 'done'; result: Uint8Array; memory: number }
  /** The core has a reason, such as a damaged file. */
  | { kind: 'refused'; report: ErrorReport; memory: number }
  /**
   * The core of the worker cannot be trusted any more, or the window has no memory for what it
   * has made.
   */
  | { kind: 'crashed'; detail: string };

/** Remembers the geometry of the last question; its worker is the one for the next, if possible. */
let calculator: Calculator | undefined;

/** What the window needs to show the answer to the last question. */
export const bytesToShow = () => calculator?.bytesToShow() ?? 0;

/** The same in a worker and in the window. */
export function carryOut({ name, file, options }: Job, onProgress: (part: number) => void) {
  switch (name) {
    case 'tighten':
      return tighten(file);
    case 'loosen':
      return loosen(file);
    case 'readFile':
      return readFile(file, options, onProgress);
    case 'convertFile':
      return convertFile(file, options);
    case 'checkPrint':
      return checkPrint(file, options, onProgress);
    case 'makeAhead':
      return makeAhead(file, onProgress);
    case 'calculate':
      calculator ??= new Calculator();
      return calculator.answer(file) ?? new Uint8Array();
  }
}
