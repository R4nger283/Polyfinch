import { describe, expect, it, vi } from 'vitest';
import type { Viewport } from '../../viewport';
import { bringSaved } from './bringSaved';
import type { ReadMaterial } from './savedMaterials';

const none = { shiftKey: false, ctrlKey: false };
const place = { x: 10, y: 20 };

function setUp() {
  const free = vi.fn();
  const material: ReadMaterial = { saved: { free }, name: 'Pas' };
  let give: (material: ReadMaterial | null) => void = () => undefined;
  const reading = new Promise<ReadMaterial | null>((resolve) => {
    give = resolve;
  });
  const inner = { move: vi.fn(), finish: vi.fn(), cancel: vi.fn(), stands: () => true };
  const bringPaint = vi.fn<Viewport['bringPaint']>(() => inner);
  let done: () => void = () => undefined;
  const carryOut = vi.fn(
    () =>
      new Promise<void>((resolve) => {
        done = resolve;
      }),
  );
  const viewport = { bringPaint, surfaceUnder: () => ({ objects: [7] }) };
  const drag = bringSaved({ viewport, session: { prepare: () => null }, reading, carryOut });
  return {
    ...{ drag, inner, bringPaint, carryOut, free, material },
    read: (it: ReadMaterial | null) => {
      give(it);
    },
    done: () => {
      done();
    },
    settle: () => new Promise((resolve) => setTimeout(resolve)),
  };
}

describe('bringSaved', () => {
  it('shows it where the pointer is as soon as the file was read', async () => {
    const { drag, inner, bringPaint, read, material, free, settle } = setUp();
    drag.move(place, none);
    expect(bringPaint).not.toHaveBeenCalled();
    read(material);
    await settle();
    expect(inner.move).toHaveBeenCalledWith(place, none);
    drag.finish(none);
    await settle();
    expect(inner.finish).toHaveBeenCalledOnce();
    expect(free).toHaveBeenCalledOnce();
  });

  it('paints a moment later when somebody lets go before that', async () => {
    const { drag, bringPaint, carryOut, read, material, free, done, settle } = setUp();
    drag.move(place, none);
    expect(drag.stands()).toBe(true);
    drag.finish(none);
    read(material);
    await settle();
    expect(bringPaint).not.toHaveBeenCalled();
    expect(carryOut).toHaveBeenCalledWith({ ...material, on: { objects: [7] } }, expect.anything());
    // Still needed: the surface is being laid out flat.
    expect(free).not.toHaveBeenCalled();
    done();
    await settle();
    expect(free).toHaveBeenCalledOnce();
  });

  it('keeps it until what goes on after the pull is done', async () => {
    const { drag, inner, bringPaint, read, material, free, done, settle } = setUp();
    read(material);
    await settle();
    const [, handOver] = bringPaint.mock.calls[0]!;
    inner.finish.mockImplementation(() => {
      handOver({ ...material, on: { objects: [7] } }, () => Promise.resolve());
    });
    drag.finish(none);
    await settle();
    expect(free).not.toHaveBeenCalled();
    done();
    await settle();
    expect(free).toHaveBeenCalledOnce();
  });

  it('gives it back when the pull is called off or the file cannot be read', async () => {
    const { drag, read, material, free, bringPaint, settle } = setUp();
    drag.move(place, none);
    drag.cancel();
    read(material);
    await settle();
    expect(bringPaint).not.toHaveBeenCalled();
    expect(free).toHaveBeenCalledOnce();

    const damaged = setUp();
    damaged.read(null);
    damaged.drag.move(place, none);
    await damaged.settle();
    damaged.drag.finish(none);
    await damaged.settle();
    expect(damaged.carryOut).not.toHaveBeenCalled();
  });
});
