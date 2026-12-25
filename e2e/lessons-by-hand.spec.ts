/**
 * Every lesson as a beginner does it: with the pointer and the fields, never with "do it for me".
 * To look at the steps: `LESSON_PICTURES=1 npm run e2e -- lessons-by-hand.spec.ts`.
 */
import type { Page } from '@playwright/test';
import { byId, getEditInfo, getObjects, pagePoint, settle } from './app';
import { begin, drag, inSight, onArrow, picture, pull, step, type } from './guide';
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
