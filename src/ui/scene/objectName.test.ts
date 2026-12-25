import i18next from 'i18next';
import { expect, it } from 'vitest';
import { initI18n } from '../i18n';
import { objectName } from './objectName';

it('follows the language, except for names that the user gave', async () => {
  await initI18n('tr');
  const cube = { key: 'shape.cube', custom: null, number: 1 };
  const names = () =>
    [cube, { ...cube, number: 2 }, { ...cube, custom: 'Masa', number: 3 }].map((name) =>
      objectName(i18next.t, name),
    );
  expect(names()).toEqual(['Küp', 'Küp 2', 'Masa 3']);
  await i18next.changeLanguage('en');
  expect(names()).toEqual(['Cube', 'Cube 2', 'Masa 3']);
  expect(objectName(i18next.t, { ...cube, key: 'shape.unknown' })).toBe('Unnamed object');
});
