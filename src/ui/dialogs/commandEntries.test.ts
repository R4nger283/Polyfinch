import i18next from 'i18next';
import { beforeAll, describe, expect, it } from 'vitest';
import { initI18n } from '../i18n';
import { languages } from '../i18n/language';
import { foldText } from '../tools/search';
import { tools } from '../tools/registry';
import { toolText } from '../tools/toolText';
import type { Lessons } from '../useLessons';
import { findCommands } from './commandEntries';

const lesson = (id: string, title: string, summary = '') => ({
  ...{ id, title, summary },
  open: () => undefined,
});
const some: Lessons = {
  all: [lesson('table', 'İlk modelin: masa'), lesson('cup', 'Bardak yap')],
  about: (ids) => (ids.includes('tool.extrude') ? lesson('cup', 'Bardak yap') : null),
};
const idsFor = (query: string, lessons = some, level: 'basic' | 'advanced' = 'basic') =>
  findCommands(i18next.t, query, level, lessons).map(({ id }) => id);

beforeAll(async () => {
  await initI18n('tr');
});

describe('findCommands', () => {
  it.each(languages)('puts the tool whose whole name was typed first (%s)', async (language) => {
    await i18next.changeLanguage(language);
    const searched = tools.filter(({ id }) => id !== 'commandSearch');
    const nameOf = (tool: (typeof tools)[number]) => toolText(i18next.t, tool, 'name');
    // The worst that can happen: for every tool there is a lesson of exactly the same name.
    const all = searched.map((tool) => lesson(tool.id, nameOf(tool), nameOf(tool)));
    const wrong = searched.flatMap((tool) => {
      const [first] = findCommands(i18next.t, nameOf(tool), 'basic', { ...some, all });
      // Two tools may share a name, e.g. one of each mode; then either of them is right.
      const isRight = first?.tool && foldText(nameOf(first.tool)) === foldText(nameOf(tool));
      return isRight ? [] : [`${tool.id} "${nameOf(tool)}": ${first?.id ?? 'nothing'}`];
    });
    await i18next.changeLanguage('tr');
    expect(wrong).toEqual([]);
  });

  it('finds lessons by their title and by the word lesson, but lists none without a query', () => {
    expect(idsFor('masa')[0]).toBe('lesson.table');
    expect(idsFor('ders')).toEqual(expect.arrayContaining(['lesson.table', 'lesson.cup']));
    expect(idsFor(' ', some, 'advanced').filter((id) => id.startsWith('lesson.'))).toEqual([]);
    expect(idsFor('yercekimi')).toEqual([]);
  });

  it('gives a tool the lesson that teaches it', () => {
    const [extrude] = findCommands(i18next.t, 'extrude', 'basic', some);
    expect(extrude).toMatchObject({ id: 'extrude', lesson: { id: 'cup' } });
  });

  it('shows advanced tools without a query only in advanced mode', () => {
    expect(idsFor('')).not.toContain('addIcosphere');
    expect(idsFor('', some, 'advanced')).toContain('addIcosphere');
    expect(idsFor('ico sphere')).toContain('addIcosphere');
  });
});
