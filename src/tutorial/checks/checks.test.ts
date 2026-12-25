import { describe, expect, it } from 'vitest';
import type { EditInfo, ObjectInfo } from '../../session';
import type { CameraState } from '../../viewport';
import type { Facts } from '../types';
import { checks, passes, type CheckContext } from './index';

type Vec3 = [number, number, number];

/** A box of this size whose base stands with its middle at `position`. */
function box(id: number, size: Vec3, position: Vec3, extra: Partial<ObjectInfo> = {}): ObjectInfo {
  const [x, y, z] = size;
  const corner = (side: number, height: number): Vec3 => [
    position[0] + (side * x) / 2,
    position[1] + (side * y) / 2,
    position[2] + height,
  ];
  return {
    ...{
      id,
      ...{ meshId: id, shapeId: id, sourceId: id },
      ...{ sourceMin: [-x / 2, -y / 2, 0], sourceMax: [x / 2, y / 2, z] },
      modifiers: [],
      ...{ hole: false, role: 'solid', uncut: null },
      name: { key: 'shape.cube', custom: null, number: 1 },
    },
    transform: { position, rotation: [0, 0, 0, 1], scale: [1, 1, 1] },
    ...{ degrees: [0, 0, 0], visible: true, seen: true, selected: false },
    ...{ group: null, follows: null },
    ...{ pointCount: 8, faceCount: 6, triangleCount: 12, size },
    ...{ localMin: [-x / 2, -y / 2, 0], localMax: [x / 2, y / 2, z] },
    ...{ boundsMin: corner(-1, 0), boundsMax: corner(1, z) },
    ...extra,
  };
}
const camera: CameraState = { target: [0, 0, 0], distance: 6, yaw: 0, pitch: 0.5, flat: false };
const facts = (change: Partial<Facts> = {}): Facts => ({
  ...{ objects: [], edit: null, history: { done: 0, undone: 0 }, camera, overview: null },
  ...change,
});

function measure(name: string, now: Facts, more: Partial<CheckContext> = {}) {
  const check = checks.scene[name] ?? checks.ui[name];
  if (!check) throw new Error(`no check ${name}`);
  const values = check.measure({ now, before: now, target: null, other: null, ...more });
  if (values) expect(Object.keys(values)).toEqual(check.fields);
  return values;
}

const table = box(1, [2, 1, 0.1], [0, 0, 0.7]);

describe('checks of objects', () => {
  it('scene.selection counts', () => {
    const objects = [table, box(2, [1, 1, 1], [5, 0, 0], { selected: true })];
    expect(measure('scene.selection', facts({ objects }))).toEqual({ count: 1 });
  });

  it('history.steps counts', () => {
    const history = { done: 3, undone: 1 };
    expect(measure('history.steps', facts({ history }))).toEqual(history);
  });

  it('object.exists also answers for something that is gone', () => {
    expect(measure('object.exists', facts(), { target: table })).toEqual({ exists: true });
    expect(measure('object.exists', facts())).toEqual({ exists: false });
  });

  it('object.selected', () => {
    expect(measure('object.selected', facts(), { target: table })).toEqual({ selected: false });
    expect(measure('object.selected', facts())).toBeNull();
  });

  it('object.size knows how flat something is', () => {
    expect(measure('object.size', facts(), { target: table })).toEqual({
      ...{ x: 2, y: 1, z: 0.1, longest: 2, flatness: 0.05 },
    });
  });

  it('object.place measures from where the step began', () => {
    const before = facts({ objects: [box(1, [2, 1, 0.1], [0, 3, 4.7])] });
    expect(measure('object.place', facts(), { target: table, before })).toEqual({
      ...{ x: 0, y: 0, bottom: 0.7, top: expect.closeTo(0.8) as number, moved: 5 },
    });
    expect(measure('object.place', facts(), { target: table })).toMatchObject({ moved: 0 });
  });

  it('object.turn measures the angle since the step began, whichever way', () => {
    const turned = (angle: number): ObjectInfo => {
      const rotation = [0, 0, Math.sin(angle / 2), Math.cos(angle / 2)] as const;
      return { ...table, transform: { ...table.transform, rotation: [...rotation] } };
    };
    const before = facts({ objects: [table] });
    const turn = (angle: number) =>
      measure('object.turn', facts(), { target: turned(angle), before })?.angle;
    expect(turn(Math.PI / 2)).toBeCloseTo(Math.PI / 2);
    expect(turn(-Math.PI / 2)).toBeCloseTo(Math.PI / 2);
    // Three quarters to the left are one to the right.
    expect(turn((3 * Math.PI) / 2)).toBeCloseTo(Math.PI / 2);
    expect(turn(0)).toBe(0);
  });

  it('object.gap is negative when they overlap', () => {
    const gapTo = (height: number) =>
      measure('object.gap', facts(), { target: table, other: box(2, [1, 1, height], [0, 0, 0]) });
    expect(gapTo(0.5)).toEqual({ gap: expect.closeTo(0.2) as number });
    expect(gapTo(0.8)).toEqual({ gap: expect.closeTo(-0.1) as number });
    expect(measure('object.gap', facts(), { target: table })).toBeNull();
  });

  it('object.support takes only what stands below and reaches up', () => {
    const leg = (id: number, x: number, y: number, height = 0.7, bottom = 0) =>
      box(id, [0.1, 0.1, height], [x, y, bottom]);
    const support = (...legs: ObjectInfo[]) =>
      measure('object.support', facts({ objects: [table, ...legs] }), { target: table });
    const nothing = { count: 0, corners: 0, grounded: 0 };
    expect(support()).toEqual(nothing);
    expect(support(leg(2, -0.9, -0.4), leg(3, -0.8, -0.3))).toEqual({
      ...{ count: 2, corners: 1, grounded: 1 },
    });
    const four = [leg(2, -0.9, -0.4), leg(3, 0.9, -0.4), leg(4, -0.9, 0.4), leg(5, 0.9, 0.4)];
    expect(support(...four)).toEqual({ count: 4, corners: 4, grounded: 4 });
    // Beside it, too short, a little too short, hidden.
    expect(support(leg(2, 1.2, 0), leg(3, 0.9, 0.4, 0.4))).toEqual(nothing);
    expect(support(leg(2, 0.9, 0.4, 0.66))).toEqual({ count: 1, corners: 1, grounded: 1 });
    expect(support({ ...leg(2, 0.9, 0.4), visible: false })).toEqual(nothing);
    // Hanging below it, and a little above the ground.
    const hanging = support(leg(2, 0.9, 0.4, 0.1, 0.6), leg(3, -0.9, 0.4, 0.68, 0.02));
    expect(hanging).toEqual({ count: 2, corners: 2, grounded: 1 });
  });
});

describe('checks of editing', () => {
  const cup = box(7, [1, 1, 2], [0, 0, 1]);
  const edit: EditInfo = {
    ...{ object: 7, kind: 'faces', mirror: false, selected: 1, selectedPoints: 4 },
    ...{ selectedFaces: 1, points: 8, edges: 12, faces: 6, openEdges: 0, sharpEdges: 0 },
    ...{ middle: [0, 0, 1.5], boundsMin: [-0.4, -0.4, 1.5], boundsMax: [0.4, 0.4, 1.5] },
    direction: [0, 0, 1],
  };

  it('edit.mode is about one object', () => {
    const now = facts({ edit });
    const kind = 'faces';
    expect(measure('edit.mode', now, { target: cup })).toEqual({ editing: true, kind });
    const none = { editing: false, kind: null };
    expect(measure('edit.mode', now, { target: table })).toEqual(none);
    expect(measure('edit.mode', facts(), { target: cup })).toEqual(none);
  });

  it('edit.selection says where the selected part is and where it looks', () => {
    expect(measure('edit.selection', facts({ edit }), { target: cup })).toEqual({
      ...{ kind: 'faces', count: 1, up: 1 },
      ...{ height: 0.25, share: expect.closeTo(0.8) as number },
    });
    const nothing = { middle: null, boundsMin: null, boundsMax: null, direction: null };
    const empty = facts({ edit: { ...edit, ...nothing, selected: 0 } });
    expect(measure('edit.selection', empty, { target: cup })).toMatchObject({ count: 0, up: 0 });
    expect(measure('edit.selection', facts(), { target: cup })).toBeNull();
    expect(measure('edit.selection', facts({ edit }), { target: table })).toBeNull();
  });
});

describe('checks of the view', () => {
  const after = (name: string, change: Partial<CameraState>, objects: ObjectInfo[] = []) =>
    measure(name, facts({ objects, camera: { ...camera, ...change } }), { before: facts() });

  it('camera.turn goes the short way round', () => {
    expect(after('camera.turn', { yaw: 2 * Math.PI - 0.4 })?.angle).toBeCloseTo(0.4);
    expect(after('camera.turn', { pitch: -0.2, yaw: 0.1 })?.angle).toBeCloseTo(0.7);
  });

  it('camera.zoom counts both ways', () => {
    expect(after('camera.zoom', { distance: 3 })).toEqual({ times: 2 });
    expect(after('camera.zoom', { distance: 9 })).toEqual({ times: 1.5 });
  });

  it('camera.slide', () => {
    expect(after('camera.slide', { target: [0, 3, 0] })).toEqual({ share: 0.5 });
  });

  it('camera.side has a name only for a straight look', () => {
    const side = (yaw: number, pitch: number) => after('camera.side', { yaw, pitch })?.side;
    expect(side(0, 0)).toBe('front');
    expect([side(Math.PI, 0), side(-Math.PI, 0)]).toEqual(['back', 'back']);
    expect([side(Math.PI / 2, 0), side(-Math.PI / 2, 0)]).toEqual(['right', 'left']);
    expect([side(2, Math.PI / 2), side(2, -Math.PI / 2)]).toEqual(['top', 'bottom']);
    expect([side(0.3, 0), side(0, 0.4)]).toEqual([null, null]);
  });

  it('camera.framing compares with where everything is seen', () => {
    const off = (target: Vec3) => {
      const overview = { ...camera, target: [1, 0, 0.5] as Vec3, distance: 4 };
      return measure('camera.framing', facts({ camera: { ...camera, target }, overview }));
    };
    expect([off([1, 0, 0.5]), off([7, 0, 0.5])]).toEqual([{ off: 0 }, { off: 1 }]);
    expect(after('camera.framing', {})).toBeNull();
  });

  it('has nothing to measure without a view', () => {
    for (const name of Object.keys(checks.ui)) {
      expect(measure(name, facts({ camera: null }))).toBeNull();
    }
  });
});

describe('passes', () => {
  it('wants every operator that is given', () => {
    expect(passes(3, { gt: 2, lt: 4 })).toBe(true);
    expect(passes(3, { gt: 2, lt: 3 })).toBe(false);
    expect([passes(1, { between: [1, 2] }), passes(2.1, { between: [1, 2] })]).toEqual([
      true,
      false,
    ]);
    expect([passes('a', { in: ['b', 'a'] }), passes('c', { in: ['b', 'a'] })]).toEqual([
      true,
      false,
    ]);
  });

  it('is generous with rounding, not with kinds of values', () => {
    expect(passes(0.1 + 0.2, { eq: 0.3 })).toBe(true);
    expect(passes(0.3 + 0.001, { eq: 0.3 })).toBe(false);
    expect([passes('5', { gt: 1 }), passes('5', { eq: 5 }), passes(null, { eq: null })]).toEqual([
      ...[false, false, true],
    ]);
  });
});
