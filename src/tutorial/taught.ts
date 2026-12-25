import type { Lesson } from './types';

/**
 * Finds the lesson that teaches something, by its `data-tutorial-id`. The lessons say so
 * themselves with what they highlight, so a new one is found without a list to look after.
 */
export function whoTeaches(lessons: readonly Lesson[]): (tutorialId: string) => Lesson | null {
  const teachers = new Map<string, Lesson>();
  // A short lesson about one tool goes before the long ones, which only pass by. Among those the
  // first one is where the tool is new.
  const isShort = ({ kind }: Lesson) => kind === 'tip';
  const inOrder = [...lessons.filter(isShort), ...lessons.filter((lesson) => !isShort(lesson))];
  for (const lesson of inOrder) {
    for (const id of lesson.steps.flatMap(({ highlight }) => highlight ?? [])) {
      if (!teachers.has(id)) teachers.set(id, lesson);
    }
  }
  return (tutorialId) => teachers.get(tutorialId) ?? null;
}
