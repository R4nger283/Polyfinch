import type { Page } from '@playwright/test';
import type { Command } from '../src/session/types.ts';
import {
  byId,
  chooseFrom,
  colorDistance,
  execute,
  getEditInfo,
  getObjects,
  pagePoint,
  settle,
  undo,
  viewColors,
  type AppWindow,
} from './app';
import { expect, test } from './test';

/** The first cube and its mirror image, whose middle is 3 m to the right. Seen from the front. */
async function mirroredCube(app: Page) {
  const [{ id } = { id: 0 }] = await getObjects(app);
  await execute(app, { name: 'selection.set', params: { objects: [id] } });
  await execute(app, {
    name: 'modifier.add',
    params: { objects: [id], modifier: { kind: 'mirror', offset: 1.5 } },
  });
  await byId(app, 'view.front').click();
  await byId(app, 'nav.showAll').click();
  await settle(app);
  return id;
}

const only = async (app: Page) => {
  const [object, ...others] = await getObjects(app);
  if (!object || others.length > 0) throw new Error('expected exactly one object');
  return object;
};

test('what an effect makes is seen, measured and clicked like the rest', async ({ app }) => {
  const id = await mirroredCube(app);
  expect(await only(app)).toMatchObject({
    size: [4, 1, 1],
    faceCount: 12,
    boundsMax: [3.5, 0.5, 1],
  });
  await expect(byId(app, 'object.size.x')).toHaveValue(/^4/);

  await execute(app, { name: 'selection.set', params: { objects: [] } });
  const beside = await pagePoint(app, [1.5, -0.5, 0.5]);
  await app.mouse.click(beside.x, beside.y);
  expect((await only(app)).selected).toBe(false);
  const twin = await pagePoint(app, [3.3, -0.5, 0.2]);
  await app.mouse.click(twin.x, twin.y);
  expect(await only(app)).toMatchObject({ id, selected: true });

  // What was selected, then the effect.
  await undo(app);
  await undo(app);
  expect(await only(app)).toMatchObject({ size: [1, 1, 1], modifiers: [] });
});

test('editing changes the object below its effect, and the effect follows', async ({ app }) => {
  const id = await mirroredCube(app);
  const { sourceId, meshId } = await only(app);
  expect(meshId).not.toBe(sourceId);
  const steps: Command[] = [
    { name: 'edit.start', params: { object: id, kind: 'faces' } },
    { name: 'edit.select', params: { elements: { faces: [1] } } },
    { name: 'mesh.move', params: { offset: [0, 0, 1] } },
  ];
  for (const step of steps) await execute(app, step);
  // Six faces can be edited, twelve are shown.
  expect(await getEditInfo(app)).toMatchObject({ faces: 6, selected: 1 });
  expect(await only(app)).toMatchObject({ sourceId, meshId, faceCount: 12, size: [4, 1, 2] });
  await settle(app);

  await execute(app, { name: 'edit.stop', params: {} });
  await execute(app, { name: 'selection.set', params: { objects: [] } });
  const top = await pagePoint(app, [3.3, -0.5, 1.7]);
  await app.mouse.click(top.x, top.y);
  expect((await only(app)).selected).toBe(true);

  await execute(app, { name: 'modifier.makePermanent', params: { objects: [id], index: 0 } });
  const baked = await only(app);
  expect(baked).toMatchObject({ modifiers: [], faceCount: 12, size: [4, 1, 2] });
  expect(baked.meshId).toBe(baked.sourceId);
});

const mirrorOf = async (app: Page, index = 0) => {
  const step = (await only(app)).modifiers[index];
  if (step?.modifier.kind !== 'mirror') throw new Error('expected a mirror');
  return { ...step.modifier, enabled: step.enabled };
};

test('effects are added, set, ordered and made permanent in the properties', async ({ app }) => {
  const [{ id } = { id: 0 }] = await getObjects(app);
  await app.keyboard.press('F6');
  await expect(app.getByRole('status')).toContainText('seç');
  await execute(app, { name: 'selection.set', params: { objects: [id] } });
  await app.keyboard.press('F6');
  await byId(app, 'menuItem.mirrorEffect').click();
  await expect(app.getByRole('status')).toContainText('Ayna eklendi');
  await expect(byId(app, 'effect.1.settings')).toHaveAttribute('aria-expanded', 'true');
  // Even in a low window what comes next is in sight.
  await expect(byId(app, 'effect.1.makePermanent')).toBeInViewport({ ratio: 1 });

  const place = byId(app, 'effect.1.place');
  await place.fill('150 cm');
  await place.press('Enter');
  expect(await mirrorOf(app)).toMatchObject({ offset: 1.5 });
  await expect(byId(app, 'object.size.x')).toHaveValue(/^4/);
  await chooseFrom(app, 'effect.1.side', 'left');
  expect(await mirrorOf(app)).toMatchObject({ keep: 'negative', offset: 1.5 });
  await chooseFrom(app, 'effect.1.sides', 'z');
  expect(await mirrorOf(app)).toMatchObject({ axis: 'z', keep: 'negative' });
  await undo(app);
  await undo(app);

  await byId(app, 'effect.1.on').click();
  expect(await only(app)).toMatchObject({ size: [1, 1, 1], modifiers: [{ enabled: false }] });
  await expect(byId(app, 'effect.1.makePermanent')).toBeHidden();
  await byId(app, 'effect.1.on').click();

  // The next one gets what the first one makes.
  await byId(app, 'tool.addEffect').click();
  await byId(app, 'menuItem.mirrorEffect').click();
  await expect(byId(app, 'effect.2.settings')).toHaveAttribute('aria-expanded', 'true');
  await expect(byId(app, 'effect.1.settings')).toHaveAttribute('aria-expanded', 'false');
  await expect(byId(app, 'effect.1.up')).toBeDisabled();
  await byId(app, 'effect.2.up').focus();
  await app.keyboard.press('Enter');
  expect([await mirrorOf(app, 0), await mirrorOf(app, 1)]).toMatchObject([
    { offset: 0 },
    { offset: 1.5 },
  ]);
  await expect(byId(app, 'effect.1.settings')).toHaveAttribute('aria-expanded', 'true');
  await expect(byId(app, 'effect.1.down')).toBeFocused();
  await byId(app, 'effect.1.remove').click();
  expect(await mirrorOf(app)).toMatchObject({ offset: 1.5 });

  await byId(app, 'effect.1.settings').click();
  await byId(app, 'effect.1.makePermanent').click();
  expect(await only(app)).toMatchObject({ modifiers: [], faceCount: 12, size: [4, 1, 1] });
});

test('copies stand in a row or around a centre, and grow together where they touch', async ({
  app,
}) => {
  const [{ id } = { id: 0 }] = await getObjects(app);
  await execute(app, { name: 'selection.set', params: { objects: [id] } });
  const add = async (effect: string) => {
    await byId(app, 'tool.addEffect').click();
    await byId(app, `menuItem.${effect}`).click();
    await settle(app);
  };
  const enter = async (field: string, text: string) => {
    await byId(app, `effect.1.${field}`).fill(text);
    await byId(app, `effect.1.${field}`).press('Enter');
    await settle(app);
  };

  await add('repeatEffect');
  // With gaps, or it would look like one long box.
  expect(await only(app)).toMatchObject({ faceCount: 18, size: [3.5, 1, 1] });
  await enter('count', '5');
  await enter('gapX', '0');
  expect(await only(app)).toMatchObject({ faceCount: 22, size: [5, 1, 1] });
  await chooseFrom(app, 'effect.1.join', 'no');
  expect(await only(app)).toMatchObject({ faceCount: 30, size: [5, 1, 1] });
  await chooseFrom(app, 'effect.1.beside', 'top');
  await enter('gapX', '50 cm');
  expect(await only(app)).toMatchObject({ faceCount: 30, size: [3, 1, 5] });
  const slider = byId(app, 'effect.1.count.slider');
  await slider.focus();
  await app.keyboard.press('ArrowRight');
  expect(await only(app)).toMatchObject({ faceCount: 36, size: [3.5, 1, 6] });
  await byId(app, 'effect.1.remove').click();

  await add('repeatAroundEffect');
  // Six around a place 1.5 m to the left, and half a metre of a cube on either side.
  let circle = await only(app);
  expect(circle.faceCount).toBe(36);
  expect(circle.size[0]).toBeCloseTo(4, 2);
  await enter('angle', '180');
  circle = await only(app);
  expect(circle.modifiers[0]?.modifier).toMatchObject({ kind: 'repeatAround', count: 6 });
  expect(circle.size[1]).toBeLessThan(2.6);
  await chooseFrom(app, 'effect.1.axis', 'y');
  await expect(byId(app, 'effect.1.centerZ')).toBeVisible();
  await expect(byId(app, 'effect.1.centerY')).toBeHidden();
  await enter('rise', '2');
  expect((await only(app)).size[1]).toBeCloseTo(11, 2);
});

test('a rough shape becomes round, and is still edited as the cage around it', async ({ app }) => {
  const [{ id } = { id: 0 }] = await getObjects(app);
  await execute(app, { name: 'selection.set', params: { objects: [id] } });
  await byId(app, 'tool.addEffect').click();
  await byId(app, 'menuItem.smoothSurfaceEffect').click();
  expect((await only(app)).faceCount).toBe(6 * 16);
  await byId(app, 'effect.1.level').fill('3');
  await byId(app, 'effect.1.level').press('Enter');
  await byId(app, 'view.front').click();
  await byId(app, 'nav.showAll').click();
  await settle(app);
  const round = await only(app);
  expect(round.faceCount).toBe(6 * 64);
  expect(round.size[0]).toBeLessThan(0.9);

  await execute(app, { name: 'edit.start', params: { object: id, kind: 'points' } });
  await byId(app, 'tool.select').click();
  await settle(app);
  const canvas = await byId(app, 'viewport.canvas').boundingBox();
  if (!canvas) throw new Error('no view');
  const places = [
    [0, -0.5, 0.35],
    // Inside the cube, but beside what became of it.
    [-0.47, -0.5, 0.9],
    [-0.75, -0.5, 0.9],
  ].map((place) => pagePoint(app, place));
  const [middle, corner, outside] = await viewColors(
    app,
    (await Promise.all(places)).map(({ x, y }) => ({
      x: (x - canvas.x) / canvas.width,
      y: (y - canvas.y) / canvas.height,
    })),
  );
  if (!middle || !corner || !outside) throw new Error('no colours');
  expect(colorDistance(middle, outside)).toBeGreaterThan(40);
  expect(colorDistance(corner, outside)).toBeLessThan(10);

  // The corner of the cube, where nothing of the round shape is.
  const at = await pagePoint(app, [-0.5, -0.5, 1]);
  await app.mouse.click(at.x, at.y);
  expect(await getEditInfo(app)).toMatchObject({ points: 8, selected: 1 });
});

test('a box without a lid gets walls that stay as thick when it is stretched', async ({ app }) => {
  const [{ id } = { id: 0 }] = await getObjects(app);
  await execute(app, { name: 'edit.start', params: { object: id, kind: 'faces' } });
  await execute(app, { name: 'edit.select', params: { elements: { faces: [1] } } });
  await execute(app, { name: 'mesh.delete', params: {} });
  await execute(app, { name: 'edit.stop', params: {} });
  await byId(app, 'tool.addEffect').click();
  await byId(app, 'menuItem.thickenEffect').click();
  const thickness = byId(app, 'effect.1.thickness');
  await expect(thickness).toHaveValue('5 cm');
  // Five walls with two sides, and the rim.
  expect((await only(app)).faceCount).toBe(14);

  const size = async () => {
    const object = await only(app);
    return object.size.map((it) => Number(it.toFixed(3)));
  };
  expect(await size()).toEqual([1, 1, 1]);
  await thickness.fill('10');
  await thickness.press('Enter');
  await execute(app, { name: 'object.setSize', params: { object: id, size: [3, 1, 1] } });
  await expect(thickness).toHaveValue('10 cm');
  await chooseFrom(app, 'effect.1.wall', 'outside');
  expect(await size()).toEqual([3.2, 1.2, 1.1]);
  // Asked for the size of the whole, it stands for the whole.
  await execute(app, { name: 'object.setSize', params: { object: id, size: [3, 2, 1] } });
  expect(await size()).toEqual([3, 2, 1]);
});

test('all sharp edges are rounded at once, and what has none says so', async ({ app }) => {
  const [{ id } = { id: 0 }] = await getObjects(app);
  await execute(app, { name: 'selection.set', params: { objects: [id] } });
  await byId(app, 'tool.addEffect').click();
  await byId(app, 'menuItem.roundEdgesEffect').click();
  await expect(byId(app, 'effect.1.width')).toHaveValue('5 cm');
  const steps = byId(app, 'effect.1.steps');
  await expect(steps).toHaveValue('3');
  const round = await only(app);
  expect(round.faceCount).toBeGreaterThan(6 + 12 * 3);
  expect(round.size).toEqual([1, 1, 1]);
  await steps.fill('1');
  await steps.press('Enter');
  expect((await only(app)).faceCount).toBe(6 + 12 + 8);

  const problem = byId(app, 'effect.1.problem');
  await expect(problem).toBeHidden();
  await byId(app, 'effect.1.angle').fill('100');
  await byId(app, 'effect.1.angle').press('Enter');
  await expect(problem).toContainText('yumuşatılacak kadar keskin bir kenar yok');
  expect((await only(app)).faceCount).toBe(6);
});

test('a pole is bent, twisted and tapered without being divided before', async ({ app }) => {
  const [{ id } = { id: 0 }] = await getObjects(app);
  await execute(app, { name: 'selection.set', params: { objects: [id] } });
  await execute(app, { name: 'object.setSize', params: { object: id, size: [3, 0.5, 0.5] } });
  const add = async (kind: string) => {
    await byId(app, 'tool.addEffect').click();
    await byId(app, `menuItem.${kind}Effect`).click();
  };
  const size = async () => (await only(app)).size;
  await add('bend');
  // It lies on its side, so the right end goes up.
  await expect(byId(app, 'effect.1.end')).toHaveAttribute('data-value', 'right');
  await expect(byId(app, 'effect.1.angle')).toHaveValue('90°');
  expect((await only(app)).faceCount).toBe(4 * 12 + 2);
  const radius = 3 / (Math.PI / 2);
  expect((await size())[2]).toBeCloseTo(radius + 0.25, 3);
  await byId(app, 'effect.1.steps').fill('4');
  await byId(app, 'effect.1.steps').press('Enter');
  expect((await only(app)).faceCount).toBe(4 * 4 + 2);
  await app.keyboard.press('Control+z');
  await app.keyboard.press('Control+z');
  expect((await size())[2]).toBeCloseTo(0.5, 5);

  await add('twist');
  await byId(app, 'effect.1.angle').fill('45');
  await byId(app, 'effect.1.angle').press('Enter');
  expect((await size())[2]).toBeCloseTo(0.5 * Math.SQRT2, 4);
  await byId(app, 'effect.1.remove').click();

  await add('taper');
  await byId(app, 'effect.1.size').fill('0');
  await byId(app, 'effect.1.size').press('Enter');
  // A pyramid on its side.
  expect((await only(app)).faceCount).toBe(5);
  expect((await size())[0]).toBeCloseTo(3, 5);
});

test('effects for the advanced make a fine shape lighter', async ({ app }) => {
  const [{ id } = { id: 0 }] = await getObjects(app);
  await execute(app, { name: 'object.delete', params: { objects: [id] } });
  const shape = { kind: 'icosphere', radius: 1, subdivisions: 4 } as const;
  await execute(app, { name: 'object.add', params: { shape, position: [0, 0, 1] } });
  const { faceCount } = await only(app);
  await byId(app, 'tool.addEffect').click();
  await expect(byId(app, 'menuItem.mirrorEffect')).toBeVisible();
  await expect(byId(app, 'menuItem.simplifyEffect')).toBeHidden();
  await app.keyboard.press('Escape');
  await byId(app, 'level.switch').click();
  await byId(app, 'tool.addEffect').click();
  await byId(app, 'menuItem.simplifyEffect').click();
  const share = byId(app, 'effect.1.share');
  await expect(share).toHaveValue('50 %');
  await expect.poll(async () => (await only(app)).faceCount).toBe(faceCount / 2);
  await share.fill('10');
  await share.press('Enter');
  await expect.poll(async () => (await only(app)).faceCount).toBe(faceCount / 10);
  const { size } = await only(app);
  for (const side of size) expect(side).toBeCloseTo(2, 1);

  // The same as a number, typed or ready.
  const triangles = byId(app, 'effect.1.triangles');
  await expect(triangles).toHaveValue(String(faceCount / 10));
  // A separator of the thousands.
  await triangles.fill('1.200');
  await triangles.press('Enter');
  await expect.poll(async () => (await only(app)).triangleCount).toBe(1200);
  await triangles.fill('300');
  await triangles.press('Enter');
  await expect.poll(async () => (await only(app)).triangleCount).toBe(300);
  const ready = byId(app, 'effect.1.triangles.1000');
  await expect(ready).toHaveAttribute('aria-pressed', 'false');
  await ready.click();
  await expect(ready).toHaveAttribute('aria-pressed', 'true');
  await expect.poll(async () => (await only(app)).triangleCount).toBe(1000);
  await expect(triangles).toHaveValue('1000');
});

test('the slider shows every place on the way and is one step in the history', async ({ app }) => {
  const id = await mirroredCube(app);
  const slider = byId(app, 'effect.1.place.slider');
  await slider.scrollIntoViewIfNeeded();
  const box = await slider.boundingBox();
  if (!box) throw new Error('no slider');
  const y = box.y + box.height / 2;
  const offset = async () => (await mirrorOf(app)).offset;

  const drag = async () => {
    await app.mouse.move(box.x + box.width / 2, y);
    await app.mouse.down();
    await app.mouse.move(box.x + box.width * 0.6, y, { steps: 4 });
  };
  await drag();
  const onTheWay = await offset();
  expect(onTheWay).not.toBe(1.5);
  await app.keyboard.press('Escape');
  expect(await offset()).toBe(1.5);
  // The button is still down.
  await app.mouse.move(box.x + box.width * 0.7, y, { steps: 3 });
  await app.mouse.up();
  expect(await offset()).toBe(1.5);
  expect((await only(app)).selected).toBe(true);

  await drag();
  await app.mouse.up();
  expect(await offset()).toBe(onTheWay);
  await undo(app);
  expect(await offset()).toBe(1.5);

  // With the keys it moves by one step each time, and letters are shortcuts all the same.
  await slider.focus();
  await app.keyboard.press('ArrowLeft');
  expect(await offset()).toBeCloseTo(1.48);
  await app.keyboard.press('Home');
  expect(await offset()).toBeLessThan(-1);
  await app.keyboard.press('Delete');
  expect(await getObjects(app)).toEqual([]);
  await undo(app);
  await undo(app);
  await undo(app);
  expect(await only(app)).toMatchObject({ id, modifiers: [{ modifier: { offset: 1.5 } }] });
});

test('while editing, the object is solid and what its effects make is a veil', async ({ app }) => {
  const id = await mirroredCube(app);
  const colors = async () => {
    await settle(app);
    // The tools for editing take more room beside it.
    const canvas = await byId(app, 'viewport.canvas').boundingBox();
    if (!canvas) throw new Error('no view');
    const places = [
      // Beside the handles of the tool.
      [-0.35, -0.5, 0.3],
      [3.35, -0.5, 0.3],
      [1.4, -0.5, 0.3],
    ];
    const points = await Promise.all(places.map((place) => pagePoint(app, place)));
    const at = points.map(({ x, y }) => ({
      x: (x - canvas.x) / canvas.width,
      y: (y - canvas.y) / canvas.height,
    }));
    const [own, twin, ground] = await viewColors(app, at);
    if (!own || !twin || !ground) throw new Error('no colours');
    return { own, twin, ground };
  };
  const before = await colors();
  expect(colorDistance(before.own, before.twin)).toBeLessThan(5);

  await execute(app, { name: 'edit.start', params: { object: id, kind: 'faces' } });
  const { own, twin, ground } = await colors();
  expect(colorDistance(own, before.own)).toBeLessThan(5);
  expect(colorDistance(twin, own)).toBeGreaterThan(20);
  expect(colorDistance(twin, ground)).toBeGreaterThan(20);
});

/** A grid of 10 m whose effects take longer than a frame. */
async function largeGrid(app: Page) {
  await app.evaluate(() => (window as AppWindow).__polyfinch.session.loadTestGrid?.(200));
  const { id } = await only(app);
  await execute(app, { name: 'selection.set', params: { objects: [id] } });
  return id;
}
const width = async (app: Page) => (await only(app)).size[0];

test('an effect that takes long is calculated while the user goes on', async ({ app }) => {
  let letGo = () => undefined as void;
  const gate = new Promise<void>((resolve) => (letGo = resolve));
  await app.route(/session\/worker\.ts/, async (route) => {
    await gate;
    await route.continue();
  });
  const id = await largeGrid(app);
  // Not with `execute`, which waits until nothing is left to calculate.
  await app.evaluate((object) => {
    (window as AppWindow).__polyfinch.session.execute({
      name: 'modifier.add',
      params: { objects: [object], modifier: { kind: 'mirror', offset: 6 } },
    });
  }, id);
  await expect(byId(app, 'job.calculating')).toContainText('Efekt hesaplanıyor');
  expect(await width(app)).toBeCloseTo(10);
  await byId(app, 'tool.addCube').click();
  expect(await getObjects(app)).toHaveLength(2);
  letGo();
  await expect(byId(app, 'job.calculating')).toBeHidden();
  const grid = (await getObjects(app)).find((object) => object.id === id);
  expect(grid?.size[0]).toBeCloseTo(22);
});

test('whatever the slider passes, in the end its last place is shown', async ({ app }) => {
  const id = await largeGrid(app);
  await execute(app, {
    name: 'modifier.add',
    params: { objects: [id], modifier: { kind: 'mirror', offset: 6 } },
  });
  await settle(app);
  expect(await width(app)).toBeCloseTo(22);
  const slider = byId(app, 'effect.1.place.slider');
  await slider.scrollIntoViewIfNeeded();
  const box = await slider.boundingBox();
  if (!box) throw new Error('no slider');
  const y = box.y + box.height / 2;
  await app.mouse.move(box.x + box.width / 2, y);
  await app.mouse.down();
  const seen = new Set<number>();
  for (let step = 0; step <= 40; step += 1) {
    await app.mouse.move(box.x + box.width * (0.55 + 0.01 * step), y);
    seen.add(await width(app));
  }
  await app.mouse.up();
  await settle(app);
  const { size } = await only(app);
  const { offset = 0 } = await mirrorOf(app);
  // 5 m on both sides of the middle, and as much around the mirror.
  expect(size[0]).toBeCloseTo(2 * offset + 10, 2);
  expect(offset).toBeGreaterThan(6);
  // It did not stand still on the way.
  expect(seen.size).toBeGreaterThan(2);
  await undo(app);
  expect(await width(app)).toBeCloseTo(22);
});

test('what there is no memory to show is left out, and the program goes on', async ({ app }) => {
  // The first worker gets no more memory; the one after it is as usual.
  const worker = /session\/worker\.ts/;
  const body = `
    globalThis.ArrayBuffer = class extends ArrayBuffer {
      constructor(bytes) {
        if (bytes > 50_000_000) throw new RangeError('Array buffer allocation failed');
        super(bytes);
      }
    };
    await import('/src/session/worker.ts?worker_file&type=module&real');`;
  const answer = { contentType: 'text/javascript', body };
  await app.route(worker, (route) => route.fulfill(answer), { times: 1 });
  const id = await largeGrid(app);
  const repeat = (count: number) => ({ kind: 'repeat', count, join: false }) as const;
  await execute(app, {
    name: 'modifier.add',
    params: { objects: [id], modifier: repeat(40) },
  });
  await expect(byId(app, 'effect.1.problem')).toContainText('belleği yetmedi');
  expect(await width(app)).toBeCloseTo(10);
  // What it has learned about this computer does not stand in the way of less.
  await execute(app, {
    name: 'modifier.set',
    params: { objects: [id], index: 0, modifier: repeat(3) },
  });
  await expect(byId(app, 'effect.1.problem')).toBeHidden();
  expect(await width(app)).toBeCloseTo(30);
});

test('an effect that cannot be calculated says why', async ({ app }) => {
  const id = await mirroredCube(app);
  const problem = byId(app, 'effect.1.problem');
  await expect(problem).toBeHidden();
  const set = (offset: number): Command => ({
    name: 'modifier.set',
    params: { objects: [id], index: 0, modifier: { kind: 'mirror', offset } },
  });
  await execute(app, set(900_000));
  await expect(problem).toContainText('bir nesnenin olabileceğinden büyük');
  expect(await width(app)).toBeCloseTo(1);
  await byId(app, 'effect.1.makePermanent').click();
  await expect(app.getByRole('status')).not.toBeEmpty();
  expect((await only(app)).modifiers).toHaveLength(1);
  await execute(app, set(1.5));
  await expect(problem).toBeHidden();
  expect(await width(app)).toBeCloseTo(4);
});
