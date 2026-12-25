import { expect, it } from 'vitest';
import { CoreError } from '../../session';
import { GpuUnavailableError } from '../../viewport';
import { classifyProblem, isCoreCrash } from './classify';

const panic = new WebAssembly.RuntimeError('unreachable');
const loadFailed = new CoreError('core.loadFailed', 'error.core.loadFailed');

it('recognises each kind of problem', () => {
  expect(classifyProblem(new GpuUnavailableError()).kind).toBe('gpu');
  expect(classifyProblem(loadFailed).kind).toBe('start');
  expect(classifyProblem(panic).kind).toBe('crash');
  expect(classifyProblem(new Error('while drawing', { cause: panic })).kind).toBe('crash');
  expect(classifyProblem(new CoreError('core.crashed', 'error.core.crashed')).kind).toBe('crash');
  expect(classifyProblem(new TypeError('x is undefined')).kind).toBe('unexpected');
  expect(classifyProblem('plain text')).toEqual({ kind: 'unexpected', detail: 'plain text' });
});

it('calls a panic while loading a start problem, not a crash', () => {
  const error = new CoreError('core.loadFailed', 'error.core.loadFailed');
  error.cause = panic;
  expect(classifyProblem(error).kind).toBe('start');
});

it('keeps the cause in the technical detail', () => {
  expect(classifyProblem(new Error('outer', { cause: panic })).detail).toBe(
    'Error: outer\n← RuntimeError: unreachable',
  );
});

it('does not take ordinary errors for a core crash', () => {
  expect(isCoreCrash(new Error('network'))).toBe(false);
  expect(isCoreCrash(new CoreError('object.notFound', 'error.object.notFound'))).toBe(false);
  expect(isCoreCrash(undefined)).toBe(false);
});
