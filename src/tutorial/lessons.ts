/** Reads the lesson files. They are part of the program, so nothing is loaded from elsewhere. */
import { PlatformError } from '../platform/errors';
import type { Lesson, LessonIndex } from './types';
import { indexProblems, lessonProblems, type Known } from './validate';

const files = import.meta.glob<unknown>('../../lessons/*/lesson.json', {
  eager: true,
  import: 'default',
});
const indexFiles = import.meta.glob<unknown>('../../lessons/index.json', {
  eager: true,
  import: 'default',
});

/** Addresses of files, not `data:` ones: the security policy of the program refuses those. */
const scenes = import.meta.glob<string>('../../lessons/*/*.polyfinch', {
  // Written out: the bundler reads these without running them, and does not follow a spread.
  eager: true,
  import: 'default',
  query: '?url&no-inline',
});
const scenePath = (folder: string, file: string) => `../../lessons/${folder}/${file}`;

/** The scene with which a lesson begins. Part of the program as well, but only read when needed. */
export async function readStartScene(folder: string, file: string): Promise<Uint8Array> {
  const address = scenes[scenePath(folder, file)];
  const answer = address === undefined ? null : await fetch(address);
  if (!answer?.ok) {
    throw new PlatformError('file.notFound', `start scene ${folder}/${file} is missing`);
  }
  return new Uint8Array(await answer.arrayBuffer());
}

/** By the name of the folder, which is the id. */
export const rawLessons: ReadonlyMap<string, unknown> = new Map(
  Object.entries(files).map(([path, lesson]) => [path.split('/').at(-2) ?? path, lesson]),
);
export const rawIndex: unknown = Object.values(indexFiles)[0];

export interface LessonShelf {
  categories: LessonIndex['categories'];
  /** Sound ones only, in the order of the index. */
  lessons: readonly Lesson[];
  /** For the log. The lessons that they are about are left out. */
  problems: readonly string[];
}

/** A lesson that asks for something that this version does not have would trap the user. */
export function loadLessons(
  known: Known,
  raw: ReadonlyMap<string, unknown> = rawLessons,
  index: unknown = rawIndex,
): LessonShelf {
  const wrongOrder = indexProblems(index, raw);
  const problems = wrongOrder.map((problem) => `index.json · ${problem}`);
  const sound = new Map<string, Lesson>();
  for (const [folder, lesson] of raw) {
    const start = scenePath(folder, '');
    const files = Object.keys(scenes).filter((path) => path.startsWith(start));
    const names = files.map((path) => path.slice(start.length));
    const found = lessonProblems(lesson, { files: new Set(names), ...known });
    problems.push(...found.map((problem) => `${folder} · ${problem}`));
    if (found.length === 0) sound.set(folder, lesson as Lesson);
  }
  const all = (index as LessonIndex | undefined)?.categories ?? [];
  const categories = all.map((category) => ({
    ...category,
    lessons: category.lessons.filter((id) => sound.has(id)),
  }));
  const lessons = categories.flatMap((category) =>
    category.lessons.flatMap((id) => sound.get(id) ?? []),
  );
  return { categories, lessons, problems };
}
