import type { Page } from '@playwright/test';
import type { Transform } from '../src/session/types.ts';
import { byId, colorDistance, execute, getObjects, settle, undo, viewColors } from './app';
import { expect, test } from './test';

// These commands come through the test hook, not through the tools on the screen.

const upright: Transform = { position: [0, 0, 0], rotation: [0, 0, 0, 1], scale: [1, 1, 1] };
const places = [0.35, 0.5, 0.65].flatMap((y) => [0.46, 0.5, 0.54].map((x) => ({ x, y })));

async function onlyId(app: Page) {
  const [object, ...others] = await getObjects(app);
  if (!object || others.length > 0) throw new Error('expected exactly one object');
  return object.id;
}

async function expectSameColors(app: Page, look: () => Promise<void>, change: () => Promise<void>) {
  await look();
  const before = await viewColors(app, places);
  await change();
  await look();
  const after = await viewColors(app, places);
  before.forEach((color, index) => {
    const difference = colorDistance(color, after[index] ?? [0, 0, 0]);
    expect(difference, `place ${index}: ${String(color)} → ${String(after[index])}`).toBeLessThan(
      6,
    );
  });
}

test('a new shape appears in the list and in the view, and undo takes it away', async ({ app }) => {
  await byId(app, 'view.front').click();
  await settle(app);
  const beside = [{ x: 0.75, y: 0.5 }];
  const [empty] = await viewColors(app, beside);

  await execute(app, {
    name: 'object.add',
    params: { shape: { kind: 'plane', size: 100, segments: 1 }, position: [0, 0, 0] },
  });
  await execute(app, {
    name: 'object.rotate',
    params: {
      objects: [(await getObjects(app))[1]?.id ?? 0],
      axis: [1, 0, 0],
      angle: Math.PI / 2,
      pivot: [0, 0, 0],
    },
  });
  await expect(byId(app, 'panel.scene')).toContainText('Düzlem');
  const [wall] = await viewColors(app, beside);
  if (!empty || !wall) throw new Error('missing colours');
  expect(colorDistance(empty, wall)).toBeGreaterThan(40);

  await undo(app);
  await undo(app);
  await expect(byId(app, 'panel.scene')).not.toContainText('Düzlem');
  const [again] = await viewColors(app, beside);
  expect(colorDistance(empty, again ?? wall)).toBeLessThan(3);
});

test('the light stays where it is when an object is turned', async ({ app }) => {
  const object = await onlyId(app);
  const look = async () => {
    await byId(app, 'view.front').click();
    await byId(app, 'nav.showAll').click();
    await settle(app);
  };
  // After a quarter turn another side of the cube is in front, and must look like the old one.
  const quarter = Math.SQRT1_2;
  await expectSameColors(app, look, () =>
    execute(app, {
      name: 'object.setTransform',
      params: { object, transform: { ...upright, rotation: [0, 0, quarter, quarter] } },
    }),
  );
});

test('a stretched shape looks like one that was made that way', async ({ app }) => {
  await execute(app, { name: 'object.delete', params: { objects: [await onlyId(app)] } });
  const cone = (height: number) =>
    execute(app, {
      name: 'object.add',
      params: { shape: { kind: 'cone', radius: 0.5, height, segments: 32 }, position: [0, 0, 0] },
    });
  const look = async () => {
    await byId(app, 'view.front').click();
    await byId(app, 'nav.showAll').click();
    await settle(app);
  };
  await cone(3);
  await expectSameColors(app, look, async () => {
    await undo(app);
    await cone(0.3);
    const object = await onlyId(app);
    await execute(app, {
      name: 'object.setTransform',
      params: { object, transform: { ...upright, scale: [1, 1, 10] } },
    });
  });
});
