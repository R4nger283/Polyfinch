import type { Page } from '@playwright/test';
import { byId, execute, getObjects, settle, undo } from './app';
import { expect, test } from './test';

const words = (app: Page) => byId(app, 'object.text.words');
const last = async (app: Page) => {
  const found = (await getObjects(app)).at(-1);
  if (!found) throw new Error('no object');
  return found;
};

test('words are typed right after they are added, and the letters follow every key', async ({
  app,
}) => {
  await byId(app, 'tool.addText').click();
  await expect(words(app)).toBeFocused();
  expect(await last(app)).toMatchObject({ selected: true, text: { words: 'Yazı' } });
  const before = (await last(app)).size;

  // What stood there is selected, so that typing replaces it.
  await app.keyboard.type('Ayşe Gül');
  await settle(app);
  const typed = await last(app);
  expect(typed.text?.words).toBe('Ayşe Gül');
  expect(typed.size[0]).toBeGreaterThan(before[0]);
  await words(app).press('Tab');

  // All of it is one step.
  await undo(app);
  expect((await last(app)).text?.words).toBe('Yazı');
  await undo(app);
  expect(await getObjects(app)).toHaveLength(1);
});

test('Esc brings the old words back, and so does an empty field', async ({ app }) => {
  await byId(app, 'tool.addText').click();
  await words(app).fill('Başka');
  await words(app).press('Escape');
  await expect(words(app)).toHaveValue('Yazı');
  await expect(words(app)).not.toBeFocused();
  expect((await last(app)).text?.words).toBe('Yazı');

  await words(app).fill('Başka');
  await words(app).fill('');
  await words(app).press('Tab');
  await expect(words(app)).toHaveValue('Yazı');
  // Neither of the two is a step.
  await undo(app);
  expect(await getObjects(app)).toHaveLength(1);
});

test('a letter that cannot be written is named, and the others stay', async ({ app }) => {
  await byId(app, 'tool.addText').click();
  await words(app).fill('Kar');
  await words(app).press('End');
  await app.keyboard.type('☃');
  await expect(app.getByRole('status')).toContainText('☃');
  await words(app).press('Tab');
  await expect(words(app)).toHaveValue('Kar');
});

test('several lines, their side, and the measures of the letters', async ({ app }) => {
  await byId(app, 'tool.addText').click();
  await expect(byId(app, 'object.text.align.left')).toHaveCount(0);
  await words(app).fill('Bir');
  await words(app).press('End');
  await words(app).press('Enter');
  await app.keyboard.type('iki üç');
  await words(app).press('Tab');
  expect((await last(app)).text?.words).toBe('Bir\niki üç');
  await byId(app, 'object.text.align.left').check({ force: true });
  expect((await last(app)).text?.align).toBe('left');

  await byId(app, 'object.text.depth').fill('5 mm');
  await byId(app, 'object.text.depth').press('Enter');
  expect((await last(app)).size[2]).toBeCloseTo(0.005, 5);
  const [wide] = (await last(app)).size;
  await byId(app, 'object.text.size').fill('1 m');
  await byId(app, 'object.text.size').press('Enter');
  expect((await last(app)).size[0]).toBeCloseTo(2 * wide, 3);
  expect((await last(app)).size[2]).toBeCloseTo(0.005, 5);
});

test('a text that is changed by hand is a shape like any other', async ({ app }) => {
  await byId(app, 'tool.addText').click();
  await words(app).press('Escape');
  await byId(app, 'mode.edit').click();
  await expect(byId(app, 'edit.text')).toBeVisible();
  await byId(app, 'mode.object').click();
  await expect(words(app)).toBeVisible();

  const { id } = await last(app);
  await execute(app, { name: 'edit.start', params: { object: id, kind: 'faces' } });
  await execute(app, { name: 'edit.selectBy', params: { by: 'all' } });
  await execute(app, { name: 'mesh.subdivide', params: { cuts: 1 } });
  await expect(byId(app, 'edit.text')).toHaveCount(0);
  await byId(app, 'mode.object').click();
  await expect(words(app)).toHaveCount(0);
  expect((await last(app)).text ?? null).toBeNull();
});
