import type { ObjectInfo } from '../../session';
import type { Facts, Value } from '../types';

export interface CheckContext {
  now: Facts;
  /** When the step began. */
  before: Facts;
  /** What `target` and `other` of the condition mean; null when that object is gone. */
  target: ObjectInfo | null;
  other: ObjectInfo | null;
}

/**
 * A named question about the scene or the view. It only measures; how much is enough stands in
 * the lesson, as `where`. Pure: the same facts always give the same answer.
 */
export interface Check {
  /** Which objects the condition has to name. */
  needs: 'nothing' | 'target' | 'targetAndOther';
  /** What `where` can ask for. */
  fields: readonly string[];
  /** Null when there is nothing to measure; the condition is then not met. */
  measure(context: CheckContext): Record<string, Value> | null;
}

export function defineCheck<Field extends string>(
  needs: Check['needs'],
  fields: readonly Field[],
  measure: (context: CheckContext) => Record<Field, Value> | null,
): Check {
  return { needs, fields, measure };
}

export const distance = (a: readonly number[], b: readonly number[]): number =>
  Math.hypot(...a.map((value, axis) => value - (b[axis] ?? 0)));
