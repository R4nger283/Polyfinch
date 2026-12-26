/** What the tests of the lessons need: to begin one, and to do its steps with the pointer. */
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import type { Page } from '@playwright/test';
import { metresPerPixel, project } from '../src/viewport/camera';
import type { ObjectInfo } from '../src/session';
import { byId, getCamera, getEditInfo, pagePoint, settle, type Point } from './app';
import { expect } from './test';

export const step = (app: Page, text: string) =>
  expect(byId(app, 'lesson.panel')).toContainText(text);

export async function begin(
  app: Page,
  lesson: string,
  answer?: () => Promise<void>,
): Promise<void> {
  await byId(app, 'tool.lessons').click();
  await byId(app, `lesson.start.${lesson}`).click();
  await answer?.();
  await byId(app, 'lesson.panel').waitFor();
  await settle(app);
}

/** Where a point of the model is on the screen; nothing may lie over it. */
export async function inSight(app: Page, point: readonly number[]): Promise<Point> {
  const place = await pagePoint(app, point);
  const seen = await app.evaluate(({ x, y }) => {
    const top = document.elementFromPoint(x, y)?.closest('[data-tutorial-id]');
    return top?.getAttribute('data-tutorial-id');
  }, place);
  expect([point, seen]).toEqual([point, 'viewport.canvas']);
  return place;
}

export async function drag(app: Page, from: Point, to: Point): Promise<void> {
  await app.mouse.move(from.x, from.y);
  await app.mouse.down();
  await app.mouse.move(to.x, to.y, { steps: 6 });
  await app.mouse.up();
  await settle(app);
}

/** Holds a button of the 3D view down and moves the pointer by so many pixels. */
export async function pull(app: Page, id: string, right: number, down: number): Promise<void> {
  const box = (await byId(app, id).boundingBox())!;
  const from = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  await drag(app, from, { x: from.x + right, y: from.y + down });
}

/** A place on the arrow of a tool, `pixels` from the middle of the object. */
export function onArrow(app: Page, object: ObjectInfo, axis: number, pixels: number) {
  const middle = object.boundsMin.map((low, side) => (low + (object.boundsMax[side] ?? 0)) / 2);
  return besideMiddle(app, middle, axis, pixels);
}

/** The same for the parts that are being edited; without an axis the cube in the middle. */
export async function onHandle(app: Page, axis: number | null = null, pixels = 88) {
  const middle = (await getEditInfo(app))!.middle!;
  return axis === null ? inSight(app, middle) : besideMiddle(app, middle, axis, pixels);
}

async function besideMiddle(app: Page, middle: number[], axis: number, pixels: number) {
  const [x = 0, y = 0, z = 0] = middle;
  const box = (await byId(app, 'viewport.canvas').boundingBox())!;
  const { depth } = project(await getCamera(app), box, [x, y, z])!;
  const way = pixels * metresPerPixel(depth, box);
  return inSight(
    app,
    middle.map((value, side) => value + (side === axis ? way : 0)),
  );
}

export async function type(app: Page, field: string, text: string): Promise<void> {
  await byId(app, field).fill(text);
  await byId(app, field).press('Enter');
  await settle(app);
}

/** With `LESSON_PICTURES=1` a picture of every step goes to `shots/lessons/<size>/`. */
export async function picture(app: Page, name: string): Promise<void> {
  if (!process.env.LESSON_PICTURES) return;
  const size = String(app.viewportSize()?.width);
  const folder = path.join(import.meta.dirname, '..', 'shots', 'lessons', size);
  await mkdir(folder, { recursive: true });
  await settle(app);
  await app.screenshot({ path: path.join(folder, `${name}.png`) });
}
