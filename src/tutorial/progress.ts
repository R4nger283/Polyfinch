/** What the user has learned so far, as the text of a small file. */

export interface Progress {
  /** Ids of finished lessons, in the order in which they were finished. */
  completed: readonly string[];
  /** Where a lesson was left; at most one, the last one that was begun. */
  current: { lesson: string; version: number; step: string } | null;
}

export const noProgress: Progress = { completed: [], current: null };

/** Never fails: what cannot be read only costs the affected part. */
export function parseProgress(contents: string | null): Progress {
  if (!contents) return noProgress;
  try {
    const value: unknown = JSON.parse(contents.replace(/^\uFEFF/, ''));
    if (typeof value !== 'object' || value === null) return noProgress;
    const { completed, current } = value as Record<string, unknown>;
    const { lesson, version, step } = (current ?? {}) as Record<string, unknown>;
    return {
      completed: Array.isArray(completed)
        ? completed.filter((id): id is string => typeof id === 'string')
        : [],
      current:
        typeof lesson === 'string' && typeof version === 'number' && typeof step === 'string'
          ? { lesson, version, step }
          : null,
    };
  } catch {
    return noProgress;
  }
}

export function serializeProgress({ completed, current }: Progress): string {
  return JSON.stringify({ format: 1, completed, current }, null, 2);
}

/** At which step to go on; 0 when the lesson has changed since, or was never left half way. */
export function stepToResume(
  { current }: Progress,
  lesson: { id: string; version: number; steps: readonly { id: string }[] },
): number {
  if (current?.lesson !== lesson.id || current.version !== lesson.version) return 0;
  return Math.max(
    lesson.steps.findIndex(({ id }) => id === current.step),
    0,
  );
}
