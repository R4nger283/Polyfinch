/** Around what and along which axes the tools work, and what fixes a transform. */
import type { Page } from '@playwright/test';
import {
  byId,
  chooseFrom,
  execute,
  getEditInfo,
  getObjects,
  pagePoint,
  settle,
  viewFrom,
  waitForApp,
} from './app';
import { expect, test } from './test';

test.use({ settings: { level: 'advanced' } });

const near = (values: readonly number[], digits = 1) =>
  values.map((value) => expect.closeTo(value, digits) as unknown);
const label = (app: Page) => byId(app, 'viewport.measure');
const chooseIn = (app: Page, group: string, name: string) =>
  byId(app, group).getByText(name, { exact: true }).click();
const object = async (app: Page, index = 0) => {
  const found = (await getObjects(app))[index];
  if (!found) throw new Error('no such object');
  return found;
};

const sixth = Math.PI / 6;
/** 30 degrees, seen from above counter-clockwise. */
const alongX = [Math.cos(sixth), Math.sin(sixth)] as const;

/** The cube of the start is selected and turned by 30 degrees, and seen from above. */
async function turnedCube(app: Page) {
  const { id } = await object(app);
  await execute(app, { name: 'selection.set', params: { objects: [id] } });
  await execute(app, {
    name: 'object.rotate',
    params: { objects: [id], axis: [0, 0, 1], angle: sixth, pivot: [0, 0, 0] },
  });
  await viewFrom(app, 'top');
  return id;
}

/** Two cubes of 1 m, one turned by 30 degrees; both are selected. */
async function twoCubes(app: Page) {
  await turnedCube(app);
  // To the left: on the right the buttons for the view would cover the handles.
  await execute(app, {
    name: 'object.add',
    params: { shape: { kind: 'cube', size: 1 }, position: [-2, 0, 0] },
  });
  const ids = (await getObjects(app)).map(({ id }) => id);
  await execute(app, { name: 'selection.set', params: { objects: ids } });
  return ids;
}

/** Pulls from a place that is `from` pixels beside where a point of the model is seen. */
async function pullAt(app: Page, point: number[], from: readonly number[], by: readonly number[]) {
  const middle = await pagePoint(app, point);
  const [x, y] = [middle.x + (from[0] ?? 0), middle.y - (from[1] ?? 0)];
  await app.mouse.move(x, y);
  await app.mouse.down();
  await app.mouse.move(x + (by[0] ?? 0), y - (by[1] ?? 0), { steps: 4 });
}
const times = (direction: readonly number[], length: number) => direction.map((it) => it * length);

/** The model shows the same while the button is down and after it was let go. */
async function drop(app: Page, index = 0) {
  const { transform, boundsMin, boundsMax } = await object(app, index);
  await app.mouse.up();
  const after = await object(app, index);
  expect(after.transform).toEqual(transform);
  expect([after.boundsMin, after.boundsMax]).toEqual([boundsMin, boundsMax]);
  return after;
}

test('the choices are there in Advanced mode, for the tools that have them', async ({ app }) => {
  await turnedCube(app);
  await expect(byId(app, 'frame.axes')).toBeVisible();
  await expect(byId(app, 'frame.around')).toHaveCount(0);
  await app.keyboard.press('e');
  await expect(byId(app, 'frame.around')).toContainText('OrtaMerkez noktası');
  await app.keyboard.press('q');
  await expect(byId(app, 'frame.axes')).toHaveCount(0);
});

test('a turned object moves along its own axes', async ({ app }) => {
  await turnedCube(app);
  await chooseIn(app, 'frame.axes', 'Nesne');
  await settle(app);
  // Where the arrow of the world would be there is nothing to take any more.
  await pullAt(app, [0, 0, 0.5], times(alongX, 75), [60, 0]);
  await expect(label(app)).toHaveText(/^X /);
  const { position } = (await object(app)).transform;
  expect(position[0]).toBeGreaterThan(0.2);
  expect(position[1] / position[0]).toBeCloseTo(Math.tan(sixth), 4);
  await app.keyboard.press('2');
  await expect(label(app)).toHaveText('X 2 m');
  await app.keyboard.press('Enter');
  await app.mouse.up();
  expect((await object(app)).transform.position).toEqual(near([...times(alongX, 2), 0], 5));

  // Y locks to the Y axis of the object, too.
  await app.keyboard.press('Control+z');
  await pullAt(app, [0.1, 0.1, 1], [0, 0], [0, 80]);
  await app.keyboard.press('y');
  await expect(label(app)).toHaveText(/^Y /);
  const [x, y] = (await object(app)).transform.position;
  expect(x / y).toBeCloseTo(-Math.tan(sixth), 4);
  await drop(app);
});

test('a turned object turns around its own axis and its center point', async ({ app }) => {
  const id = await turnedCube(app);
  await app.keyboard.press('e');
  await chooseIn(app, 'frame.axes', 'Nesne');
  await chooseIn(app, 'frame.around', 'Merkez noktası');
  await viewFrom(app, 'front');
  // Its Y axis points to the back and to the left; the ring around it stands at the center point.
  await execute(app, {
    name: 'object.rotate',
    params: { objects: [id], axis: [0, 0, 1], angle: -sixth, pivot: [0, 0, 0] },
  });
  await execute(app, {
    name: 'object.rotate',
    params: { objects: [id], axis: [0, 1, 0], angle: sixth, pivot: [0, 0, 0] },
  });
  await pullAt(app, [0, 0, 0], [55, 55], [-55, 23]);
  await expect(label(app)).toHaveText(/^Y -/);
  for (const key of ['3', '0']) await app.keyboard.press(key);
  const { transform } = await drop(app);
  // Back to where it was: the typed number goes on in the direction of the hand.
  expect(transform.position).toEqual(near([0, 0, 0], 5));
  expect(transform.rotation.map(Math.abs)).toEqual(near([0, 0, 0, 1], 5));
});

test('several objects turn each around its own center point, or together', async ({ app }) => {
  await twoCubes(app);
  await app.keyboard.press('e');
  await expect(byId(app, 'frame.around')).toContainText('Kendi merkezleri');
  await chooseIn(app, 'frame.around', 'Kendi merkezleri');
  await settle(app);
  const [first, second] = await getObjects(app);
  if (!first || !second) throw new Error('two objects expected');
  const middle = [0, 1, 2].map(
    (axis) =>
      (Math.min(first.boundsMin[axis] ?? 0, second.boundsMin[axis] ?? 0) +
        Math.max(first.boundsMax[axis] ?? 0, second.boundsMax[axis] ?? 0)) /
      2,
  );
  await pullAt(app, middle, [55, 55], [0, -110]);
  await expect(label(app)).toHaveText(/^Z -/);
  await app.keyboard.press('9');
  await app.keyboard.press('0');
  await drop(app, 1);
  const places = (await getObjects(app)).map(({ transform }) => transform.position);
  expect(places).toEqual([near([0, 0, 0], 5), near([-2, 0, 0], 5)]);

  // The panel tells how it was done, and changing it there does it again in that way.
  await expect(byId(app, 'lastOperation.around')).toHaveAttribute('data-value', 'origins');
  await expect(byId(app, 'lastOperation.axes')).toHaveAttribute('data-value', 'world');
  await chooseFrom(app, 'lastOperation.around', 'middle');
  await settle(app);
  const moved = await object(app, 1);
  expect(moved.transform.position[0]).toBeGreaterThan(-1.5);
  await chooseFrom(app, 'lastOperation.axes', 'one');
  await expect(byId(app, 'lastOperation.axes')).toHaveAttribute('data-value', 'one');
  await app.keyboard.press('Control+z');
  expect((await object(app, 1)).transform.position).toEqual([-2, 0, 0]);
});

test('sizes change along the object or the world, and the chosen place stays', async ({ app }) => {
  await turnedCube(app);
  await app.keyboard.press('r');
  // For one object the usual place is its center point.
  await expect(
    byId(app, 'frame.around').getByRole('radio', { checked: true }),
  ).toHaveAccessibleName('Merkez noktası');
  await pullAt(app, [0, 0, 0.5], times(alongX, 86), times(alongX, 40));
  await expect(label(app)).toHaveText(/^X \d/);
  await app.keyboard.press('2');
  let after = await drop(app);
  expect(after.size).toEqual(near([2, 1, 1], 5));
  expect(after.transform.rotation).toEqual(
    near([0, 0, Math.sin(sixth / 2), Math.cos(sixth / 2)], 5),
  );
  await app.keyboard.press('Control+z');

  await chooseIn(app, 'frame.around', 'Orta');
  await pullAt(app, [0, 0, 0.5], [0, 0], [40, 40]);
  await app.keyboard.press('3');
  after = await drop(app);
  expect([after.boundsMin[2], after.boundsMax[2]]).toEqual(near([-1, 2], 5));
  await app.keyboard.press('Control+z');

  // Along the world only how many times is known. A turned cube keeps its right angles: each of
  // its sides grows as much as it points that way.
  await chooseIn(app, 'frame.axes', 'Dünya');
  await pullAt(app, [0, 0, 0.5], [86, 0], [40, 0]);
  await expect(label(app)).toHaveText(/^X × \d/);
  await app.keyboard.press('2');
  after = await drop(app);
  const [c, sn] = alongX;
  expect(after.size).toEqual(near([Math.hypot(2 * c, sn), Math.hypot(2 * sn, c), 1], 4));
});

test('parts follow the choice as well, and it says where they cannot', async ({ app }) => {
  await turnedCube(app);
  await chooseIn(app, 'frame.axes', 'Nesne');
  await app.keyboard.press('Tab');
  await app.keyboard.press('Control+a');
  await settle(app);
  await pullAt(app, [0, 0, 0.5], times(alongX, 75), times(alongX, 40));
  await app.keyboard.press('1');
  await app.keyboard.press('Enter');
  await app.mouse.up();
  expect((await getEditInfo(app))?.middle).toEqual(near([...alongX, 0.5], 4));
  await app.keyboard.press('Control+z');

  await app.keyboard.press('r');
  const world = byId(app, 'frame.axes').getByRole('radio', { name: 'Dünya' });
  await expect(world).toHaveAttribute('aria-disabled', 'true');
  // It looks quiet but still answers; Playwright would wait until it is enabled.
  await byId(app, 'frame.axes').getByText('Dünya', { exact: true }).click({ force: true });
  await expect(app.getByRole('status')).toContainText('yalnızca nesnenin kendi eksenleri');
  await expect(world).not.toBeChecked();
});

test('the choices survive a restart and mean nothing in Basic mode', async ({ app }) => {
  // Before anything is changed, otherwise the restart would ask about unsaved work.
  await chooseIn(app, 'frame.axes', 'Nesne');
  const saved = () => app.evaluate(() => localStorage.getItem('polyfinch.settings') ?? '{}');
  await expect
    .poll(async () => JSON.parse(await saved()) as unknown)
    .toMatchObject({
      moveAxes: 'own',
    });
  await app.reload();
  await waitForApp(app);
  await turnedCube(app);
  const own = byId(app, 'frame.axes').getByRole('radio', { name: 'Nesne' });
  await expect(own).toBeChecked();

  await byId(app, 'level.switch').click();
  await expect(byId(app, 'frame.axes')).toHaveCount(0);
  await pullAt(app, [0, 0, 0.5], [75, 0], [60, 0]);
  const { position } = (await drop(app)).transform;
  expect(position[0]).toBeGreaterThan(0.2);
  expect(position[1]).toBe(0);
});

test('a transform is fixed: the object looks the same and stands straight', async ({ app }) => {
  await turnedCube(app);
  const { boundsMin, boundsMax } = await object(app);
  await byId(app, 'tool.applyTransform').first().click();
  await settle(app);
  const after = await object(app);
  expect(after.transform).toMatchObject({ rotation: [0, 0, 0, 1], scale: [1, 1, 1] });
  expect([...after.boundsMin, ...after.boundsMax]).toEqual(near([...boundsMin, ...boundsMax], 4));

  // The panel can take back a part of it, or add the position.
  await expect(byId(app, 'lastOperation.position')).toHaveAttribute('data-value', 'no');
  await chooseFrom(app, 'lastOperation.position', 'yes');
  await expect(byId(app, 'lastOperation.position')).toHaveAttribute('data-value', 'yes');
  await app.keyboard.press('Control+z');
  expect((await object(app)).transform.rotation[2]).toBeCloseTo(Math.sin(sixth / 2), 5);
});

test('fixing can be adjusted until nothing is left of it, and back', async ({ app }) => {
  await turnedCube(app);
  await byId(app, 'tool.applyTransform').first().click();
  const rotation = byId(app, 'lastOperation.rotation');
  await chooseFrom(app, 'lastOperation.rotation', 'no');
  await settle(app);
  // The size was never changed. The list stays as it was put.
  await expect(rotation).toHaveAttribute('data-value', 'no');
  expect((await object(app)).transform.rotation[2]).toBeCloseTo(Math.sin(sixth / 2), 5);
  await chooseFrom(app, 'lastOperation.rotation', 'yes');
  await expect(rotation).toHaveAttribute('data-value', 'yes');
  expect((await object(app)).transform.rotation).toEqual([0, 0, 0, 1]);
});

test('it says so when linked copies are not linked any more', async ({ app }) => {
  const id = await turnedCube(app);
  await execute(app, {
    name: 'object.duplicate',
    params: { objects: [id], offset: [2, 0, 0], linked: true },
  });
  const shapes = async () => new Set((await getObjects(app)).map(({ meshId }) => meshId)).size;
  expect(await shapes()).toBe(1);
  await app.keyboard.press('Control+Shift+KeyA');
  expect(await shapes()).toBe(2);
  await expect(app.getByRole('status')).toContainText('Bağlı kopyaların bağı koptu');
  await app.keyboard.press('Control+z');
  expect(await shapes()).toBe(1);

  // Both together stay linked, and there is nothing to say.
  await execute(app, {
    name: 'selection.set',
    params: { objects: (await getObjects(app)).map((it) => it.id) },
  });
  await app.keyboard.press('Control+Shift+KeyA');
  expect(await shapes()).toBe(1);
  await expect(app.getByRole('status')).not.toContainText('koptu');
});

test('the last entry of the longest menu can be reached in the smallest window', async ({
  app,
}) => {
  await byId(app, 'menu.edit').click();
  await byId(app, 'menuItem.settings').click();
  await expect(app.getByRole('dialog')).toBeVisible();
});

test.describe('in Basic mode', () => {
  test.use({ settings: { level: 'basic' } });

  // An opened glTF file can have such copies, and nobody told the user.
  test('a shared shape is shown and can be separated, also while editing', async ({ app }) => {
    const { id } = await object(app);
    const note = byId(app, 'object.sharedWith');
    const separate = byId(app, 'tool.makeUnique');
    await execute(app, { name: 'selection.set', params: { objects: [id] } });
    await expect(byId(app, 'object.name')).toBeVisible();
    await expect(note.or(separate)).toHaveCount(0);
    for (const x of [2, 4]) {
      await execute(app, {
        name: 'object.duplicate',
        params: { objects: [id], offset: [x, 0, 0], linked: true },
      });
    }
    await expect(note).toContainText('Şekli 2 nesneyle ortak');
    await expect(separate).toBeVisible();
    await expect(byId(app, 'tool.duplicateLinked')).toHaveCount(0);

    await app.keyboard.press('Digit3');
    await expect(byId(app, 'edit.properties').locator(note)).toContainText('2 nesneyle ortak');
    await app.keyboard.press('Control+a');
    await app.keyboard.press('b');
    const faces = async () => (await getObjects(app)).map(({ faceCount }) => faceCount);
    expect(await faces()).toEqual([24, 24, 24]);
    await separate.click();
    await expect(note.or(separate)).toHaveCount(0);
    // It goes on with the same faces, and the others stay as they are.
    expect((await getEditInfo(app))?.selected).toBe(24);
    await app.keyboard.press('b');
    expect(await faces()).toEqual([24, 24, 96]);
  });
});

test('a linked copy changes together with the first one until it is separated', async ({ app }) => {
  const { id } = await object(app);
  await execute(app, { name: 'selection.set', params: { objects: [id] } });
  await expect(byId(app, 'object.sharedWith')).toHaveCount(0);
  await app.keyboard.press('Control+Shift+KeyD');
  await expect(byId(app, 'object.sharedWith')).toContainText('Şekli 1 nesneyle ortak');
  await byId(app, 'tool.duplicateLinked').click();
  await expect(byId(app, 'object.sharedWith')).toContainText('Şekli 2 nesneyle ortak');

  // Divided faces show up in all three of them.
  const faces = async () => (await getObjects(app)).map(({ faceCount }) => faceCount);
  expect(await faces()).toEqual([6, 6, 6]);
  await app.keyboard.press('Digit3');
  await app.keyboard.press('Control+a');
  await app.keyboard.press('b');
  await app.keyboard.press('Tab');
  const [first, ...others] = await faces();
  expect(first).toBeGreaterThan(6);
  expect(others).toEqual([first, first]);

  await app.keyboard.press('Control+Shift+KeyU');
  await expect(byId(app, 'object.sharedWith')).toHaveCount(0);
  const [a, b, c] = (await getObjects(app)).map(({ meshId }) => meshId);
  expect(a).toBe(b);
  expect(c).not.toBe(a);
  // Several at once: how many of them share their shape.
  await app.keyboard.press('Control+a');
  await expect(byId(app, 'object.sharedWith')).toContainText('2 tanesinin');
  // Alone nothing is left to separate, and it says so.
  await execute(app, { name: 'selection.set', params: { objects: [(await object(app, 2)).id] } });
  await byId(app, 'tool.makeUnique').click();
  await expect(app.getByRole('status')).toContainText('zaten istediğin gibi');
});
