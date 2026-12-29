/** Pictures to put into the program, and what the model looks like on the screen. */
import type { Page } from '@playwright/test';
import { byId, colorDistance, pagePoint, settle, viewColors, type Color } from './app';

/** Red, green, blue and yellow, so that turning and mirroring can be told apart. */
const QUARTERS: readonly Color[] = [
  [220, 40, 40],
  [40, 180, 60],
  [40, 70, 220],
  [240, 210, 40],
];

interface Drawing {
  width: number;
  height: number;
  /** Upper left, upper right, lower left, lower right; a fourth number is the alpha, 0 to 1. */
  quarters: readonly (readonly number[])[];
  type?: 'image/png' | 'image/jpeg';
}

/** Draws a picture in the page and gives the bytes of its file. */
export async function pictureFile(app: Page, change: Partial<Drawing> = {}): Promise<number[]> {
  const drawing = { width: 60, height: 40, quarters: QUARTERS, ...change };
  return app.evaluate(async ({ width, height, quarters, type = 'image/png' }) => {
    const canvas = new OffscreenCanvas(width, height);
    const context = canvas.getContext('2d');
    if (!context) throw new Error('no 2D canvas');
    quarters.forEach(([red = 0, green = 0, blue = 0, alpha = 1], index) => {
      context.fillStyle = `rgba(${[red, green, blue, alpha].join()})`;
      const [column, row] = [index % 2, Math.floor(index / 2)];
      context.fillRect((column * width) / 2, (row * height) / 2, width / 2, height / 2);
    });
    const blob = await canvas.convertToBlob({ type, quality: 1 });
    return [...new Uint8Array(await blob.arrayBuffer())];
  }, drawing);
}

/** The light makes a colour brighter or darker, but not another one. */
const isShadeOf = (seen: Color, wanted: Color) => {
  const [a, b] = [seen, wanted].map((color) => {
    const most = Math.max(...color, 1);
    return color.map((channel) => (255 * channel) / most) as Color;
  });
  return colorDistance(a!, b!) < 40;
};

/** The colours at places of the model, as they are on the screen. */
export async function colorsAt(
  app: Page,
  places: readonly (readonly number[])[],
): Promise<Color[]> {
  await settle(app);
  const box = await byId(app, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('expected the 3D view');
  const points = await Promise.all(places.map((place) => pagePoint(app, place)));
  return viewColors(
    app,
    points.map(({ x, y }) => ({ x: (x - box.x) / box.width, y: (y - box.y) / box.height })),
  );
}

/** Whether the place on the model has this colour on the screen. */
export async function shows(app: Page, point: readonly number[], wanted: Color): Promise<boolean> {
  const [seen] = await colorsAt(app, [point]);
  return seen !== undefined && isShadeOf(seen, wanted);
}
