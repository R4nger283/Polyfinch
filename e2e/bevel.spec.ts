import type { Page } from '@playwright/test';
import type { CoreSession, EditInfo } from '../src/session';
import { byId, execute, getEditInfo, getObjects, pagePoint, settle, undo } from './app';
import { expect, test } from './test';

/** Of the starting cube, which is 1 m large: the middle of the edge between its front and top. */
const EDGE = [0.1, -0.5, 1];
const TOP = [0.1, 0.1, 1];

async function edited(app: Page): Promise<EditInfo> {
  const info = await getEditInfo(app);
  if (!info) throw new Error('nothing is being edited');
  return info;
}

/** The points of the edited object, rounded to millimetres. */
const points = (app: Page) =>
  app.evaluate(() => {
    const { session } = (window as unknown as { __polyfinch: { session: CoreSession } })
      .__polyfinch;
    return session.withEditBuffers(({ points: all }) =>
      Array.from({ length: all.length / 3 }, (_, at) =>
        [...all.subarray(3 * at, 3 * at + 3)].map((value) => Math.round(value * 1000) / 1000),
      ),
    );
  });

/** The button stays down. */
async function drag(app: Page, from: number[], pixels: number) {
  const { x, y } = await pagePoint(app, from);
  await app.mouse.move(x, y);
  await app.mouse.down();
  await app.mouse.move(x, y + pixels, { steps: 5 });
}

async function release(app: Page) {
  await app.mouse.up();
  await settle(app);
}

/** Drags, but by an exact amount. */
async function dragTyped(app: Page, from: number[], amount: string) {
  await drag(app, from, 30);
  await app.keyboard.type(amount);
  await app.keyboard.press('Enter');
  await release(app);
}

test('an edge gets round as far as it is pulled, in one step', async ({ app }) => {
  await app.keyboard.press('2');
  await app.keyboard.press('u');
  await expect(byId(app, 'tool.bevel')).toHaveAttribute('aria-pressed', 'true');

  await drag(app, EDGE, 30);
  const measure = byId(app, 'viewport.measure');
  await expect(measure).toHaveText(/^\d+(,\d+)? cm$/);
  const width = async () => parseFloat((await measure.innerText()).replace(',', '.'));
  const little = await width();
  const { x, y } = await pagePoint(app, EDGE);
  await app.mouse.move(x, y + 60, { steps: 3 });
  expect(await width()).toBeCloseTo(2 * little, 0);
  expect((await edited(app)).faces).toBe(10);

  await app.keyboard.press('Escape');
  await release(app);
  // Only the edge that was taken is selected now.
  expect(await edited(app)).toMatchObject({ faces: 6, points: 8, selected: 1 });

  await drag(app, EDGE, 40);
  await release(app);
  expect(await edited(app)).toMatchObject({ kind: 'edges', faces: 10, openEdges: 0 });
  expect((await getObjects(app))[0]?.size).toEqual([1, 1, 1]);
  await undo(app);
  expect(await edited(app)).toMatchObject({ faces: 6, points: 8, selected: 1 });
});

test('a typed number is the exact width, and both numbers can be changed later', async ({
  app,
}) => {
  await app.keyboard.press('2');
  await byId(app, 'tool.bevel').click();
  await dragTyped(app, EDGE, '0,1');
  const rounded = await points(app);
  // Where the rounding begins on the top and on the front.
  for (const place of [
    [0.5, -0.4, 1],
    [-0.5, -0.4, 1],
    [0.5, -0.5, 0.9],
    [-0.5, -0.5, 0.9],
  ]) {
    expect(rounded).toContainEqual(place);
  }
  expect(rounded).not.toContainEqual([0.5, -0.5, 1]);

  const [width, steps] = [byId(app, 'lastOperation.width'), byId(app, 'lastOperation.steps')];
  await expect(width).toHaveValue('10 cm');
  await expect(steps).toHaveValue('4');
  await steps.fill('1');
  await steps.press('Enter');
  expect((await edited(app)).faces).toBe(7);
  await width.fill('25 cm');
  await width.press('Enter');
  expect(await points(app)).toContainEqual([0.5, -0.25, 1]);

  await steps.fill('33');
  await steps.press('Enter');
  await expect(app.getByRole('status')).toContainText('1 ile 32 arasında');
  await expect(steps).toHaveValue('1');
  await width.fill('0');
  await width.press('Enter');
  await expect(width).toHaveValue('0 cm');
  expect(await edited(app)).toMatchObject({ faces: 6, points: 8 });
  await app.keyboard.press('Control+z');
  expect(await edited(app)).toMatchObject({ faces: 6, points: 8 });
});

test('it stops where there is no room left, and says how wide that is', async ({ app }) => {
  await app.keyboard.press('3');
  await app.keyboard.press('u');
  // A face stands for all of its edges.
  await drag(app, TOP, 300);
  await expect(byId(app, 'viewport.measure')).toHaveText(/^(50|49,\d+) cm$/);
  await release(app);
  expect(await edited(app)).toMatchObject({ kind: 'faces', faces: 6 + 16, openEdges: 0 });
  await expect(byId(app, 'lastOperation.width')).toHaveValue(/^(50|49,\d+) cm$/);
  await app.keyboard.press('Control+z');

  await dragTyped(app, TOP, '20');
  await expect(byId(app, 'lastOperation.width')).toHaveValue(/^(50|49,\d+) cm$/);
});

test('what cannot be rounded says what to select instead', async ({ app }) => {
  const status = app.getByRole('status');
  await app.keyboard.press('1');
  await byId(app, 'tool.bevel').click();
  const corner = [0.5, -0.5, 1];
  await drag(app, corner, 30);
  await expect(status).toContainText('kenarın iki ucunu da seç');
  await release(app);
  expect(await edited(app)).toMatchObject({ faces: 6, selected: 1 });
  // With both ends of an edge selected there is one.
  await app.keyboard.down('Shift');
  const other = await pagePoint(app, [-0.5, -0.5, 1]);
  await app.mouse.click(other.x, other.y);
  await app.keyboard.up('Shift');
  await settle(app);
  await dragTyped(app, corner, '0,1');
  expect(await edited(app)).toMatchObject({ kind: 'points', faces: 10, openEdges: 0 });

  // A sheet has only open edges.
  await app.keyboard.press('Tab');
  await app.keyboard.press('Control+a');
  await app.keyboard.press('Delete');
  const shape = { kind: 'plane', size: 1, segments: 1 } as const;
  await execute(app, { name: 'object.add', params: { shape, position: [0, 0, 0] } });
  await app.keyboard.press('2');
  await drag(app, [0.1, -0.5, 0], 30);
  await expect(status).toContainText('açık kenarlar yumuşamaz');
  await release(app);
  expect((await edited(app)).faces).toBe(1);
});
