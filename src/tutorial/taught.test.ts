import { describe, expect, it } from 'vitest';
import { tools } from '../ui/tools/registry';
import { loadLessons } from './lessons';
import { isTarget } from './targets';
import { whoTeaches } from './taught';
import type { Lesson } from './types';

const { lessons } = loadLessons({ targets: (id) => isTarget(id, tools) });

describe('whoTeaches', () => {
  it('finds every lesson through what it highlights itself', () => {
    const teacher = whoTeaches(lessons);
    expect(teacher('tool.extrude')?.id).toBe('03-bardak');
    // Both lessons need it; the first one is where it is new.
    expect(teacher('tool.addCylinder')?.id).toBe('02-masa');
    expect(teacher('tool.measure')).toBeNull();
    for (const { id, steps } of lessons.filter(({ kind }) => kind !== 'challenge')) {
      const taught = steps.flatMap(({ highlight }) => highlight ?? []);
      expect(taught.some((target) => teacher(target)?.id === id)).toBe(true);
    }
  });

  it('prefers the short lesson about a single tool', () => {
    const [first] = lessons;
    if (!first) throw new Error('no lessons');
    const [step] = first.steps;
    if (!step) throw new Error('no steps');
    const tip: Lesson = {
      ...first,
      ...{ id: 'extrude-tip', kind: 'tip', steps: [{ ...step, highlight: ['tool.extrude'] }] },
    };
    expect(whoTeaches([...lessons, tip])('tool.extrude')).toBe(tip);
  });
});
