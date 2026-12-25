import type { TFunction } from 'i18next';
import type { Settings } from '../state/settings';
import { tools, type ToolDefinition } from '../tools/registry';
import { search } from '../tools/search';
import { blenderName, taughtAs, toolText } from '../tools/toolText';
import type { LessonLink, Lessons } from '../useLessons';

/** A tool, with the lesson that teaches it if there is one, or a lesson by itself. */
export type Entry = { id: string; lesson: LessonLink | null } & (
  { tool: ToolDefinition } | { tool: null; lesson: LessonLink }
);

/**
 * What the command search lists for a query, best match first. Tools stand before lessons that
 * match equally well: whoever types the whole name of a tool and presses Enter gets that tool.
 */
export function findCommands(
  t: TFunction,
  query: string,
  level: Settings['level'],
  lessons: Lessons,
): Entry[] {
  const toolEntries = tools
    .filter(({ id }) => id !== 'commandSearch')
    // Somebody who types the name of an advanced tool wants it, whatever the level is.
    .filter((tool) => query.trim() !== '' || level === 'advanced' || tool.level === 'basic')
    .map((tool) => ({
      entry: { id: tool.id, tool, lesson: lessons.about(taughtAs(tool)) } satisfies Entry,
      texts: [toolText(t, tool, 'name'), blenderName(t, tool), toolText(t, tool, 'description')],
    }));
  // Without a query this is the list of what can be done; the lessons have a list of their own.
  const lessonEntries = (query.trim() === '' ? [] : lessons.all).map((lesson) => ({
    entry: { id: `lesson.${lesson.id}`, tool: null, lesson } satisfies Entry,
    texts: [lesson.title, t('tutorial.label'), lesson.summary],
  }));
  return search<{ entry: Entry; texts: string[] }>([...toolEntries, ...lessonEntries], query).map(
    ({ entry }) => entry,
  );
}
