import { describe, expect, it, vi } from 'vitest';
import { createAligner, handlesAround } from './aligner';
import { DEFAULT_CAMERA, project, viewFrom, type Bounds } from './camera';
import { objectInfo } from './testing';
import type { AlignHandles, CameraState, ScreenPoint } from './types';

const size = { width: 1000, height: 700 };
const box: Bounds = { min: [-1, -1, 0], max: [1, 1, 1] };
const far = { ...DEFAULT_CAMERA, distance: 12 };
const rowsOf = (camera: CameraState, around = box) => {
  const { rows } = handlesAround(around, camera, size);
  return Object.fromEntries(rows.map(({ axis, places }) => ['xyz'.charAt(axis), places]));
};
const distance = (a: ScreenPoint, b: ScreenPoint) => Math.hypot(a.x - b.x, a.y - b.y);

/** The corners of the box as they are seen. */
const cornersOf = ({ min, max }: Bounds, camera: CameraState) =>
  [min[0], max[0]].flatMap((x) =>
    [min[1], max[1]].flatMap((y) =>
      [min[2], max[2]].flatMap((z) => project(camera, size, [x, y, z]) ?? []),
    ),
  );

/** Whether a place lies on the picture of the box: then a line through it has corners on both sides. */
function covers(corners: readonly ScreenPoint[], { x, y }: ScreenPoint): boolean {
  const steps = Array.from({ length: 36 }, (_, step) => (step * Math.PI) / 36);
  return steps.every((angle) => {
    const sides = corners.map((it) => (it.x - x) * Math.cos(angle) + (it.y - y) * Math.sin(angle));
    return Math.min(...sides) < 0 && Math.max(...sides) > 0;
  });
}

describe('handlesAround', () => {
  it('has a row for each direction, in the order in which the coordinates grow', () => {
    const { x, y, z } = rowsOf(far);
    // From the right and in front: X goes to the right, Y away to the left, Z up.
    expect(x?.[0].x).toBeLessThan(x?.[2].x ?? 0);
    expect(y?.[0].y).toBeGreaterThan(y?.[2].y ?? Infinity);
    expect(z?.[0].y).toBeGreaterThan(z?.[2].y ?? Infinity);
  });

  it('never covers the box, from wherever it is seen', () => {
    for (const flat of [true, false]) {
      for (let yaw = 0; yaw < 2 * Math.PI; yaw += 0.35) {
        for (const pitch of [-1.2, -0.4, 0, 0.3, 0.8, 1.4]) {
          const camera = { ...far, yaw, pitch, flat };
          const corners = cornersOf(box, camera);
          for (const [axis, places] of Object.entries(rowsOf(camera))) {
            const name = `${axis} at ${yaw.toFixed(2)} ${String(pitch)} ${String(flat)}`;
            expect(covers(corners, places[1]), name).toBe(false);
            expect(distance(places[0], places[1]), name).toBeGreaterThan(31.9);
            expect(distance(places[1], places[2]), name).toBeGreaterThan(31.9);
          }
        }
      }
    }
  });

  it('leaves out the direction of the view, in which nothing can be told apart', () => {
    expect(Object.keys(rowsOf({ ...viewFrom(far, 'front'), flat: true }))).toEqual(['x', 'z']);
    expect(Object.keys(rowsOf({ ...viewFrom(far, 'top'), flat: true }))).toEqual(['x', 'y']);
    expect(Object.keys(rowsOf(viewFrom(far, 'right')))).toEqual(['y', 'z']);
  });

  it('keeps the places apart where the box is flat or tiny', () => {
    const flat: Bounds = { min: [0, 0, 0], max: [0.001, 0.001, 0] };
    const rows = Object.values(rowsOf(far, flat));
    expect(rows).toHaveLength(3);
    for (const [low, middle, high] of rows) {
      expect(distance(low, middle)).toBeCloseTo(32, 1);
      expect(distance(middle, high)).toBeCloseTo(32, 1);
    }
  });

  it('keeps the rows out of the way of each other, also around something small', () => {
    for (const size of [0.02, 0.3, 1, 3]) {
      const small: Bounds = { min: [0, 0, 0], max: [size, size, size] };
      for (let yaw = 0; yaw < 2 * Math.PI; yaw += 0.35) {
        for (const pitch of [-1.2, -0.4, 0, 0.3, 0.8, 1.4]) {
          const all = Object.values(rowsOf({ ...far, yaw, pitch }, small));
          const name = `${String(size)} at ${yaw.toFixed(2)} ${String(pitch)}`;
          for (const [index, row] of all.entries()) {
            const others = all.slice(index + 1).flat();
            const nearest = row.flatMap((place) => others.map((it) => distance(place, it)));
            expect(Math.min(...nearest), name).toBeGreaterThan(31.9);
          }
        }
      }
    }
  });

  it('puts the upright row on the left, where the view has no buttons', () => {
    for (let yaw = 0; yaw < 2 * Math.PI; yaw += 0.35) {
      const { x, y, z } = rowsOf({ ...far, yaw, pitch: 0.4 });
      const others = [...(x ?? []), ...(y ?? [])].map((place) => place.x);
      expect(z?.[1].x, yaw.toFixed(2)).toBeLessThan(Math.min(...others) + 20);
    }
  });

  it('has none for a box around the viewer', () => {
    const { rows } = handlesAround({ min: [-90, -90, -90], max: [90, 90, 90] }, far, size);
    expect(rows).toEqual([]);
  });
});

describe('createAligner', () => {
  function setUp() {
    const chosen = new Set([1, 2]);
    const session = {
      objects: () => [1, 2, 3].map((id) => objectInfo(id, { selected: chosen.has(id) })),
      boxToAlign: vi.fn((objects: readonly number[]) => (objects.length < 2 ? null : box)),
    };
    const onChange = vi.fn<(handles: AlignHandles | null) => void>();
    const aligner = createAligner({ session, camera: () => far, size, onChange });
    return { chosen, session, aligner, onChange, last: () => onChange.mock.lastCall?.[0] };
  }

  it('is silent until it is on, and says once that it is over', () => {
    const { aligner, onChange, session, last } = setUp();
    aligner.heard('execute');
    aligner.refresh();
    expect(onChange).not.toHaveBeenCalled();
    expect(session.boxToAlign).not.toHaveBeenCalled();
    aligner.setOn(true);
    expect(last()).toMatchObject({ objects: [1, 2], anchor: null });
    expect(last()?.rows).toHaveLength(3);
    aligner.setOn(false);
    expect(last()).toBeNull();
    aligner.heard('execute');
    expect(onChange).toHaveBeenCalledTimes(2);
  });

  it('forgets the one that stays when it is not selected any more', () => {
    const { chosen, aligner, session, last } = setUp();
    aligner.setOn(true);
    aligner.setAnchor(2);
    expect(session.boxToAlign).toHaveBeenLastCalledWith([1, 2], 2);
    expect(last()).toMatchObject({ anchor: 2 });
    chosen.add(3).delete(2);
    aligner.heard('execute');
    expect(session.boxToAlign).toHaveBeenLastCalledWith([1, 3], null);
    expect(last()).toMatchObject({ objects: [1, 3], anchor: null });
    chosen.delete(3);
    aligner.heard('execute');
    expect(last()).toBeNull();
  });

  it('waits while something is on its way, of which the core knows nothing yet', () => {
    const { chosen, aligner, session, last } = setUp();
    aligner.setOn(true);
    // A new shape is pulled in, and meanwhile an effect of another object gets ready.
    chosen.clear();
    chosen.add(3);
    for (const kind of ['preview', 'results', 'preview'] as const) aligner.heard(kind);
    expect(session.boxToAlign).toHaveBeenCalledTimes(1);
    expect(last()).toMatchObject({ objects: [1, 2] });
    aligner.heard('commit');
    expect(session.boxToAlign).toHaveBeenLastCalledWith([3], null);
    expect(last()).toBeNull();
    aligner.heard('results');
    expect(session.boxToAlign).toHaveBeenCalledTimes(3);
  });

  it('only moves its handles when the view turns', () => {
    const { aligner, session, onChange } = setUp();
    aligner.setOn(true);
    aligner.refresh();
    expect(onChange).toHaveBeenCalledTimes(2);
    expect(session.boxToAlign).toHaveBeenCalledTimes(1);
  });
});
