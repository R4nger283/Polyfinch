import type { Page } from '@playwright/test';
import {
  byId,
  execute,
  getEditInfo,
  getObjects,
  pagePoint,
  settle,
  undo,
  viewColors,
  viewFrom,
} from './app';
import { expect, test } from './test';

/** Twelve sides around the Z axis. From the front, one of the upright edges stands in the middle. */
async function editCylinder(app: Page): Promise<number> {
  const shape = { kind: 'cylinder', radius: 0.5, height: 1, segments: 12 } as const;
  const all = (await getObjects(app)).map(({ id }) => id);
  await execute(app, { name: 'object.delete', params: { objects: all } });
  await execute(app, { name: 'object.add', params: { shape, position: [0, 0, 0] } });
  await viewFrom(app, 'front');
  const [cylinder] = await getObjects(app);
  if (!cylinder) throw new Error('there is no cylinder');
  await execute(app, { name: 'edit.start', params: { object: cylinder.id, kind: 'edges' } });
  return cylinder.id;
}

async function clickEdge(app: Page, point: number[]) {
  const { x, y } = await pagePoint(app, point);
  await app.mouse.click(x, y);
  await settle(app);
}

test.describe('with all tools', () => {
  test.use({ settings: { level: 'advanced' } });

  test('an edge becomes a seam, shows it, and stops being one', async ({ app }) => {
    await editCylinder(app);
    await clickEdge(app, [0, -0.5, 0.5]);
    await app.keyboard.press('Shift+F9');
    await expect(byId(app, 'edit.seamEdges')).toContainText('1 dikiş kenarı.');
    expect(await getEditInfo(app)).toMatchObject({ selected: 1, seamEdges: 1, sharpEdges: 0 });

    // With nothing selected the line is turquoise: more green and blue than red.
    await execute(app, { name: 'edit.selectBy', params: { by: 'nothing' } });
    const canvas = await byId(app, 'viewport.canvas').boundingBox();
    if (!canvas) throw new Error('no view');
    const { x, y } = await pagePoint(app, [0, -0.5, 0.5]);
    const place = { x: (x - canvas.x) / canvas.width, y: (y - canvas.y) / canvas.height };
    const [line] = await viewColors(app, [place]);
    if (!line) throw new Error('no colour');
    expect(line[1] - line[0]).toBeGreaterThan(60);
    expect(line[2] - line[0]).toBeGreaterThan(60);

    await clickEdge(app, [0, -0.5, 0.5]);
    await app.keyboard.press('Control+F9');
    await expect(byId(app, 'edit.seamEdges')).toHaveCount(0);
    await undo(app);
    expect((await getEditInfo(app))?.seamEdges).toBe(1);
  });

  test('the outline of faces becomes a seam, and it says when nothing changes', async ({ app }) => {
    await editCylinder(app);
    await app.keyboard.press('3');
    await clickEdge(app, [0.13, -0.48, 0.5]);
    await byId(app, 'tool.markSeam').click();
    await expect.poll(async () => (await getEditInfo(app))?.seamEdges).toBe(4);
    await byId(app, 'tool.markSeam').click();
    await expect(app.getByRole('status')).not.toBeEmpty();
    await byId(app, 'tool.clearSeam').click();
    await expect.poll(async () => (await getEditInfo(app))?.seamEdges).toBe(0);
  });
});

test('beginners do not see seams', async ({ app }) => {
  await editCylinder(app);
  await expect(byId(app, 'tool.flatLook')).toBeVisible();
  await expect(byId(app, 'tool.markSeam')).toHaveCount(0);
});
