/**
 * Every lesson as a beginner does it: with the pointer and the fields, never with "do it for me".
 * To look at the steps: `LESSON_PICTURES=1 npm run e2e -- lessons-by-hand.spec.ts`.
 */
import type { Page } from '@playwright/test';
import { byId, getEditInfo, getObjects, pagePoint, settle } from './app';
import { begin, drag, inSight, onArrow, onHandle, picture, pull, step, type } from './guide';
import { expect, test } from './test';

const first = async (app: Page) => (await getObjects(app))[0]!;
const chosen = async (app: Page) => (await getObjects(app)).find((object) => object.selected)!;

async function press(app: Page, id: string): Promise<void> {
  await byId(app, id).click();
  await settle(app);
}
async function clickOn(app: Page, point: readonly number[]): Promise<void> {
  const { x, y } = await inSight(app, point);
  await app.mouse.click(x, y);
  await settle(app);
}

async function chooseEffect(app: Page, id: string): Promise<void> {
  await press(app, 'tool.addEffect');
  await inFrame(app, `menuItem.${id}`);
  await press(app, `menuItem.${id}`);
}
/** The lesson points at it, and nothing covers the frame. */
async function inFrame(app: Page, id: string): Promise<void> {
  const frame = app.locator(`[data-highlight="${id}"]`);
  await expect(frame).toBeVisible();
  const [around, item] = [await frame.boundingBox(), await byId(app, id).boundingBox()];
  expect(around!.x).toBeCloseTo(item!.x - 3, 0);
  expect(around!.y).toBeCloseTo(item!.y - 3, 0);
  const layer = (selector: string) =>
    app.locator(selector).evaluate((element) => Number(getComputedStyle(element).zIndex));
  expect(await layer(`[data-highlight="${id}"]`)).toBeGreaterThan(await layer('[role="menu"]'));
}
/** With the cube in the middle: so many pixels up, or down if it is negative. */
async function resizePart(app: Page, up: number): Promise<void> {
  await press(app, 'tool.resize');
  const from = await onHandle(app);
  await drag(app, from, { x: from.x, y: from.y - up });
}
async function pullOut(app: Page, from: readonly number[], to: readonly number[]): Promise<void> {
  await press(app, 'tool.extrude');
  await drag(app, await inSight(app, from), await pagePoint(app, to));
}

for (const size of [
  { width: 1280, height: 720 },
  { width: 1920, height: 1080 },
]) {
  test.describe(`${String(size.width)} pixels wide`, () => {
    test.use({ viewport: size });

    /** The step is there; what the last one left behind has been drawn. */
    async function reach(app: Page, lesson: string, number: number, count: number) {
      await step(app, `Adım ${String(number)} / ${String(count)}`);
      await settle(app);
      await picture(app, `${lesson}-${String(number).padStart(2, '0')}`);
    }

    test('looking around, choosing and taking back', async ({ app }) => {
      const at = (number: number) => reach(app, '01', number, 11);
      await begin(app, '01-arayuz');
      await at(1);
      await press(app, 'lesson.next');
      await at(2);
      await pull(app, 'nav.orbit', -160, 20);
      await at(3);
      await pull(app, 'nav.zoom', 0, -60);
      await at(4);
      await pull(app, 'nav.pan', -140, 30);
      await at(5);
      await press(app, 'view.front');
      await at(6);
      await press(app, 'nav.showAll');
      await at(7);
      await clickOn(app, [0, -0.5, 0.5]);
      await at(8);
      await press(app, 'tool.move');
      const cube = await inSight(app, [0.3, -0.5, 0.2]);
      await drag(app, cube, { x: cube.x + 90, y: cube.y });
      await at(9);
      await press(app, 'edit.undo');
      await at(10);
      // Above the cube, seen from the front: nothing but background.
      await clickOn(app, [0, 0, 1.3]);
      await at(11);
      await press(app, 'lesson.next');
      await step(app, 'tamamladın');
      await picture(app, '01-end');
    });

    test('the table', async ({ app }) => {
      const at = (number: number) => reach(app, '02', number, 11);
      await begin(app, '02-masa');
      await at(1);
      await clickOn(app, [0, 0, 0.5]);
      await at(2);
      await press(app, 'tool.resize');
      await picture(app, '02-02-tool');
      let top = await first(app);
      await drag(app, await onArrow(app, top, 2, 88), await onArrow(app, top, 2, 4));
      await at(3);
      top = await first(app);
      await drag(app, await onArrow(app, top, 0, 88), await onArrow(app, top, 0, 150));
      await at(4);
      await type(app, 'object.position.z', '70 cm');
      await at(5);
      await press(app, 'tool.addCylinder');
      await at(6);
      await type(app, 'object.size.x', '6 cm');
      await type(app, 'object.size.y', '6 cm');
      await at(7);
      await type(app, 'object.size.z', '70 cm');
      await at(8);
      await press(app, 'tool.move');

      /** Takes the leg near the ground, where neither table nor arrows are before it. */
      async function bringLegTo(x: number, y: number) {
        const { boundsMin, boundsMax } = await first(app);
        const share = (axis: 0 | 1, part: number) =>
          boundsMin[axis] + part * (boundsMax[axis] - boundsMin[axis]);
        const [legX, legY] = (await chosen(app)).transform.position;
        const corner = await inSight(app, [share(0, x), share(1, y), 0.1]);
        await drag(app, await inSight(app, [legX, legY, 0.1]), corner);
      }
      await bringLegTo(0.07, 0.07);
      for (const [index, [x, y]] of (
        [
          [0.93, 0.07],
          [0.93, 0.93],
          [0.07, 0.93],
        ] as const
      ).entries()) {
        if (index < 2) await at(9 + index);
        await press(app, 'tool.duplicate');
        await picture(app, `02-copy-${String(index + 1)}`);
        await bringLegTo(x, y);
      }
      await at(11);
      expect(await getObjects(app)).toHaveLength(5);
      await press(app, 'nav.showAll');
      await press(app, 'lesson.next');
      await step(app, 'tamamladın');
      await picture(app, '02-end');
    });

    test('the cup', async ({ app }) => {
      const at = (number: number) => reach(app, '03', number, 10);
      await begin(app, '03-bardak');
      await at(1);
      await clickOn(app, [0, 0, 0.5]);
      await press(app, 'tool.delete');
      await at(2);
      await press(app, 'tool.addCylinder');
      await at(3);
      await press(app, 'mode.edit');
      await at(4);
      const { boundsMin, boundsMax } = await first(app);
      const [x, y] = [0, 1].map((side) => ((boundsMin[side] ?? 0) + (boundsMax[side] ?? 0)) / 2);
      const above = (aside: number, height: number) => [(x ?? 0) + aside, y ?? 0, height];
      await clickOn(app, above(0, 1));
      await at(5);
      await press(app, 'tool.inset');
      // As the arrow shows it: from the edge towards the middle.
      await drag(app, await inSight(app, above(0.45, 1)), await inSight(app, above(0.35, 1)));
      await at(6);
      await press(app, 'tool.extrude');
      await drag(app, await inSight(app, above(0, 1)), await pagePoint(app, above(0, 0.2)));
      await at(7);
      expect((await getEditInfo(app))?.middle?.[2]).toBeLessThan(0.5);
      await press(app, 'mode.object');
      await at(8);
      await press(app, 'tool.smoothLook');
      await at(9);
      await type(app, 'object.size.x', '8 cm');
      await type(app, 'object.size.y', '8 cm');
      await type(app, 'object.size.z', '10 cm');
      await at(10);
      await press(app, 'nav.focus');
      await picture(app, '03-10-focus');
      await press(app, 'lesson.next');
      await step(app, 'tamamladın');
    });

    test('the plane', async ({ app }) => {
      const at = (number: number) => reach(app, '04', number, 12);
      /** From the rim of a face towards its middle: the size of a thin wing. */
      async function inset(from: readonly number[], to: readonly number[]) {
        await press(app, 'tool.inset');
        await drag(app, await inSight(app, from), await inSight(app, to));
      }
      await begin(app, '04-ucak');
      await at(1);
      await clickOn(app, [0, 0, 1]);
      await type(app, 'object.size.x', '40 cm');
      await type(app, 'object.size.z', '40 cm');
      await type(app, 'object.size.y', '2,4 m');
      await at(2);
      await press(app, 'tool.addEffect');
      await inFrame(app, 'menuItem.mirrorEffect');
      await picture(app, '04-02-menu');
      await press(app, 'menuItem.mirrorEffect');
      await at(3);
      await press(app, 'mode.edit');
      await at(4);
      await press(app, 'tool.cutLoop');
      await clickOn(app, [0.2, 0.3, 0.4]);
      await picture(app, '04-04-one');
      await type(app, 'lastOperation.cuts', '3');
      await at(5);
      await press(app, 'tool.editFaces');
      await press(app, 'tool.resize');
      await clickOn(app, [0, -1.2, 0.2]);
      await resizePart(app, -90);
      await at(6);
      await inset([0.2, -0.3, 0.38], [0.2, -0.3, 0.26]);
      await at(7);
      await pullOut(app, [0.2, -0.3, 0.2], [1.4, -0.3, 0.2]);
      await at(8);
      await inset([0.2, 0.9, 0.38], [0.2, 0.9, 0.26]);
      await at(9);
      await pullOut(app, [0.2, 0.9, 0.2], [0.75, 0.9, 0.2]);
      await at(10);
      await inset([0, 0.62, 0.4], [0, 0.74, 0.4]);
      await at(11);
      await pullOut(app, [0, 0.9, 0.4], [0, 0.9, 1]);
      await at(12);
      await press(app, 'mode.object');
      await picture(app, '04-12-boxes');
      await chooseEffect(app, 'smoothSurfaceEffect');
      await step(app, 'tamamladın');
      await picture(app, '04-end');
      const { boundsMin, boundsMax } = await first(app);
      expect(boundsMin[0]).toBeCloseTo(-boundsMax[0]);
    });

    test('the vase', async ({ app }) => {
      const at = (number: number) => reach(app, '05', number, 12);
      await begin(app, '05-vazo');
      await at(1);
      await clickOn(app, [0, 0, 1]);
      await chooseEffect(app, 'smoothSurfaceEffect');
      await at(2);
      await type(app, 'effect.1.level', '3');
      await at(3);
      await press(app, 'mode.edit');
      await at(4);
      await pullOut(app, [0.3, -0.3, 1], [0.3, -0.3, 1.6]);
      await at(5);
      await resizePart(app, -110);
      await at(6);
      const [, , top] = (await getEditInfo(app))!.middle!;
      await pullOut(app, [0, 0, top], [0, 0, top + 0.5]);
      await at(7);
      await resizePart(app, 80);
      await at(8);
      await press(app, 'tool.delete');
      await at(9);
      await press(app, 'tool.cutLoop');
      await drag(app, await inSight(app, [0.5, -0.5, 0.5]), await pagePoint(app, [0.5, -0.5, 0.1]));
      await at(10);
      await press(app, 'mode.object');
      await at(11);
      await chooseEffect(app, 'thickenEffect');
      await at(12);
      await pull(app, 'nav.orbit', 0, 60);
      await picture(app, '05-12-inside');
      await press(app, 'lesson.next');
      await step(app, 'tamamladın');
    });

    test('the name tag', async ({ app }) => {
      const at = (number: number) => reach(app, '06', number, 12);
      await begin(app, '06-isimlik');
      await at(1);
      await clickOn(app, [0, 0, 0.05]);
      await type(app, 'object.size.x', '10 cm');
      await type(app, 'object.size.y', '3 cm');
      await type(app, 'object.size.z', '4 mm');
      await at(2);
      await press(app, 'tool.addText');
      await at(3);
      // The box is ready for it: nothing has to be clicked.
      await app.keyboard.type('Ömer');
      await picture(app, '06-03-typed');
      await app.keyboard.press('Tab');
      await at(4);
      await type(app, 'object.text.size', '15 mm');
      await type(app, 'object.text.depth', '3 mm');
      await at(5);
      await type(app, 'object.position.x', '5 mm');
      await type(app, 'object.position.y', '0');
      await type(app, 'object.position.z', '4 mm');
      await at(6);
      await press(app, 'tool.addCylinder');
      await at(7);
      await type(app, 'object.size.x', '5 mm');
      await type(app, 'object.size.y', '5 mm');
      await at(8);
      await press(app, 'tool.move');
      const [x, y] = (await chosen(app)).transform.position;
      await drag(app, await inSight(app, [x, y, 0.02]), await inSight(app, [-0.045, 0, 0.02]));
      await at(9);
      await press(app, 'tool.makeHole');
      await at(10);
      await press(app, 'tool.selectAll');
      await picture(app, '06-10-all');
      await press(app, 'tool.group');
      await at(11);
      await press(app, 'menu.file');
      await inFrame(app, 'menuItem.printCheck');
      await picture(app, '06-11-menu');
      await press(app, 'menuItem.printCheck');
      await at(12);
      await expect(byId(app, 'print.verdict')).toContainText('Baskıya hazır');
      await press(app, 'lesson.next');
      await step(app, 'tamamladın');
      await picture(app, '06-end');
    });

    test('the lamp', async ({ app }) => {
      const at = (number: number) => reach(app, '07', number, 11);
      /** Places on the side that faces the eye. */
      const [shade, foot] = [
        [0.053, -0.078, 0.36],
        [0.04, -0.058, 0.022],
      ] as const;
      const [stem, bulb] = [
        [0.0107, -0.0157, 0.102],
        [0.0217, -0.0317, 0.207],
      ] as const;
      await begin(app, '07-lamba');
      await at(1);
      await clickOn(app, shade);
      await press(app, 'color.ready.yellow');
      await at(2);
      await press(app, 'tool.mixColor');
      await picture(app, '07-02-mixer');
      const square = (await byId(app, 'color.mix').boundingBox())!;
      const position = { x: square.width * 0.8, y: square.height * 0.15 };
      await byId(app, 'color.mix').click({ position });
      await at(3);
      await clickOn(app, foot);
      await press(app, 'material.steel');
      await expect(byId(app, 'tool.material')).toHaveAttribute('aria-pressed', 'true');
      await at(4);
      const copper = byId(app, 'material.copper');
      await copper.scrollIntoViewIfNeeded();
      const box = (await copper.boundingBox())!;
      const from = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
      await drag(app, from, await inSight(app, stem));
      await at(5);
      await clickOn(app, bulb);
      await press(app, 'material.glowing');
      await at(6);
      await clickOn(app, shade);
      await press(app, 'material.colouredGlass');
      await at(7);
      await clickOn(app, foot);
      await press(app, 'mode.edit');
      await at(8);
      await clickOn(app, foot);
      await at(9);
      await press(app, 'color.ready.navy');
      await at(10);
      await press(app, 'mode.object');
      await at(11);
      await press(app, 'lesson.next');
      await step(app, 'tamamladın');
      await picture(app, '07-end');
      expect((await getObjects(app)).map(({ materials }) => materials.length)).toEqual([
        1, 2, 1, 1,
      ]);
    });

    test('the hut', async ({ app }) => {
      const at = (number: number) => reach(app, '08', number, 9);
      /** Places on the sides that face the eye. */
      const [wall, door, roof] = [
        [0.75, -1, 0.7],
        [0, -1.045, 0.6],
        [0.7, -0.8, 1.84],
      ] as const;
      const [chimney, ground] = [
        [0.6, 0.18, 2.25],
        [1.3, -1.2, 0.12],
      ] as const;
      await begin(app, '08-kulube');
      await at(1);
      await clickOn(app, wall);
      await press(app, 'material.brick');
      await expect(byId(app, 'tool.material')).toHaveAttribute('aria-pressed', 'true');
      await at(2);
      /** Whoever has learned it here goes on like that. It selects nothing. */
      const drop = async (surface: string, place: readonly [number, number, number]) => {
        const button = byId(app, `material.${surface}`);
        await button.scrollIntoViewIfNeeded();
        const box = (await button.boundingBox())!;
        const from = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
        await drag(app, from, await inSight(app, place));
      };
      await drop('planks', door);
      await at(3);
      await clickOn(app, door);
      await type(app, 'texture.turn', '90');
      await at(4);
      await drop('tiles', roof);
      await at(5);
      await clickOn(app, roof);
      await press(app, 'color.ready.red');
      await at(6);
      await clickOn(app, chimney);
      await press(app, 'material.brick');
      await at(7);
      await drop('concrete', ground);
      await at(8);
      await clickOn(app, ground);
      await type(app, 'texture.width', '80 cm');
      await at(9);
      await press(app, 'lesson.next');
      await step(app, 'tamamladın');
      await picture(app, '08-end');
      const patterns = await app.evaluate(() =>
        window.__polyfinch!.session.materials().map(({ pattern }) => pattern),
      );
      expect(patterns).toEqual(['brick', 'planks', 'tiles', 'concrete']);
    });

    test('the exercise with the pointer', async ({ app }) => {
      await begin(app, '03b-tabure');
      await picture(app, '03b-1');
      await press(app, 'lesson.hint');
      await press(app, 'tool.addCylinder');
      await picture(app, '03b-2-hint');
      for (const side of ['x', 'y']) await type(app, `object.size.${side}`, '35 cm');
      await type(app, 'object.size.z', '4 cm');
      await picture(app, '03b-3');
      await press(app, 'tool.move');
      const seat = await chosen(app);
      await drag(app, await onArrow(app, seat, 2, 60), await onArrow(app, seat, 2, 120));
      await type(app, 'object.position.z', '42 cm');
      await press(app, 'lesson.hint');
      await picture(app, '03b-4-hint');

      await press(app, 'tool.addCylinder');
      for (const side of ['x', 'y']) await type(app, `object.size.${side}`, '4 cm');
      await type(app, 'object.size.z', '42 cm');
      const [x, y] = seat.transform.position;
      for (const [index, [aside, back]] of (
        [
          [-0.1, -0.1],
          [0.1, -0.1],
          [0, 0.12],
        ] as const
      ).entries()) {
        if (index > 0) await press(app, 'tool.duplicate');
        const [legX, legY] = (await chosen(app)).transform.position;
        const from = await inSight(app, [legX, legY, 0.05]);
        await drag(app, from, await inSight(app, [x + aside, y + back, 0.05]));
        await picture(app, `03b-5-leg-${String(index + 1)}`);
      }
      await step(app, 'alıştırmasını tamamladın');
      await picture(app, '03b-end');
    });
  });
}
