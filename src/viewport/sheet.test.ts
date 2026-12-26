import { describe, expect, it } from 'vitest';
import type { ObjectInfo } from '../session';
import { cameraBasis, DEFAULT_CAMERA, exactSide, viewFrom } from './camera';
import {
  degreesOf,
  GROUND,
  looksAt,
  meet,
  pictureToFollow,
  placeOn,
  sheetAtAxis,
  sheetOnFace,
  uprightSheet,
  viewOf,
} from './sheet';
import { cross, dot, normalized, rotated, subtract, type Quat, type Vec3 } from './vectors';

const near = (a: readonly number[], b: readonly number[]) => {
  a.forEach((value, index) => {
    expect(value).toBeCloseTo(b[index] as number, 5);
  });
};
/** Around X, then Y, then Z, like the core does it. */
function turned([x, y, z]: Vec3, degrees: Vec3): Vec3 {
  const [a, b, c] = degrees.map((angle) => (angle * Math.PI) / 180) as [number, number, number];
  const first: Vec3 = [x, y * Math.cos(a) - z * Math.sin(a), y * Math.sin(a) + z * Math.cos(a)];
  const second: Vec3 = [
    first[0] * Math.cos(b) + first[2] * Math.sin(b),
    first[1],
    first[2] * Math.cos(b) - first[0] * Math.sin(b),
  ];
  return [
    second[0] * Math.cos(c) - second[1] * Math.sin(c),
    second[0] * Math.sin(c) + second[1] * Math.cos(c),
    second[2],
  ];
}
const around = (axis: Vec3, angle: number): Quat => {
  const [x, y, z] = normalized(axis);
  const sine = Math.sin(angle / 2);
  return [x * sine, y * sine, z * sine, Math.cos(angle / 2)];
};
const upright: Quat = [0, 0, 0, 1];

describe('a sheet', () => {
  it('knows its places from the front and from behind, but not from its edge', () => {
    const ray = { origin: [1, 2, 5] as Vec3, direction: [0, 0, -1] as Vec3 };
    near(meet(GROUND, ray) ?? [], [1, 2]);
    near(meet(GROUND, { origin: [1, 2, -5], direction: [0, 0, 1] }) ?? [], [1, 2]);
    expect(meet(GROUND, { ...ray, direction: [0, 0, 1] })).toBeNull();
    expect(meet(GROUND, { ...ray, direction: [1, 0, -0.01] })).toBeNull();
    near(placeOn(GROUND, [3, 4]), [3, 4, 0]);
  });

  it('says how it is turned so that the core puts it in the same place', () => {
    const face: Vec3[] = [
      [-1, -1, 1],
      [1, -1, 1],
      [1, 1, 1],
      [-1, 1, 1],
    ];
    for (let turn = 0; turn < 200; turn += 1) {
      const axis: Vec3 = [Math.sin(turn), Math.cos(2 * turn), Math.sin(3 * turn + 1)];
      const rotation = around(axis, turn / 7);
      const position: Vec3 = [turn / 10, 1, -2];
      const corners = face.map((corner) => {
        const [x, y, z] = rotated(corner, rotation);
        return [x + position[0], y + position[1], z + position[2]] as Vec3;
      });
      const front = rotated([0, 0, 1], rotation);
      const sight: Vec3 = turn % 2 === 0 ? front : [-front[0], -front[1], -front[2]];
      const sheet = sheetOnFace(corners, { position, rotation }, sight);
      if (!sheet) throw new Error('no sheet');
      const { right, up, origin } = sheet;
      const degrees = degreesOf(sheet);
      near(turned([1, 0, 0], degrees), right);
      near(turned([0, 1, 0], degrees), up);
      near(turned([0, 0, 1], degrees), sheet.front);
      // It lies in the face, looks at the viewer and is as straight as the object itself.
      expect(dot(sheet.front, sight)).toBeLessThan(0);
      near([dot(subtract(corners[0] as Vec3, origin), sheet.front)], [0]);
      const own = ([1, 0, 0] as const).map((_, index) =>
        Math.abs(
          dot(right, rotated([0, 1, 2].map((at) => Number(at === index)) as Vec3, rotation)),
        ),
      );
      expect(Math.max(...own)).toBeCloseTo(1, 5);
    }
  });

  it('lies on faces the way a wall or a table is read', () => {
    const front = sheetOnFace(
      [
        [-1, -1, 0],
        [1, -1, 0],
        [1, -1, 2],
        [-1, -1, 2],
      ],
      { position: [0, 0, 0], rotation: upright },
      [0, 1, 0],
    );
    near(front?.right ?? [], [1, 0, 0]);
    near(front?.up ?? [], [0, 0, 1]);
    near(front?.origin ?? [], [0, -1, 0]);
    expect(front && degreesOf(front)).toEqual([90, 0, 0]);
    const slope: Vec3[] = [
      [0, 0, 0],
      [1, 0, 0],
      [0, 1, 1],
    ];
    const tilted = sheetOnFace(slope, { position: [0, 0, 0], rotation: upright }, [0, 0, -1]);
    near(tilted?.right ?? [], [1, 0, 0]);
    near(tilted?.up ?? [], normalized([0, 1, 1]));
    const nothing: Vec3[] = [
      [0, 0, 0],
      [1, 0, 0],
      [2, 0, 0],
    ];
    expect(sheetOnFace(nothing, { position: [0, 0, 0], rotation: upright }, [0, 0, 1])).toBeNull();
  });

  it('stands upright in the middle of a view from the side', () => {
    const target: Vec3 = [3, 4, 5];
    for (const side of ['front', 'back', 'left', 'right'] as const) {
      const camera = { ...viewFrom(DEFAULT_CAMERA, side), target };
      const wall = uprightSheet(camera);
      near(cross(wall.right, wall.up), wall.front);
      near([dot(subtract(target, wall.origin), wall.front)], [0]);
      const axis = sheetAtAxis(camera, target);
      near(axis.origin, [3, 4, 0]);
      near(axis.front, wall.front);
      near(cross(axis.right, axis.up), axis.front);
    }
  });
});

describe('the picture to follow', () => {
  /** Two metres wide and high, and at first upright like a poster that is read from the front. */
  const card = (id: number, change: Partial<Record<keyof ObjectInfo, unknown>> = {}) =>
    ({
      ...{ id, image: {}, seen: true, selected: false },
      transform: { position: [0, id, 0], rotation: upright, scale: [1, 1, 1] },
      ...{ boundsMin: [-1, id, -1], boundsMax: [1, id, 1] },
      ...change,
    }) as unknown as ObjectInfo;
  const turnedBy = (rotation: Quat) => ({
    transform: { position: [0, 0, 0], rotation, scale: [1, 1, 1] },
  });
  const poster: Vec3[] = [
    [-1, 0, -1],
    [1, 0, -1],
    [1, 0, 1],
    [-1, 0, 1],
  ];
  function follow(objects: ObjectInfo[], isUpright = false) {
    const session = {
      objects: () => objects,
      faceCorners(id: number) {
        const { position, rotation } = objects.find((object) => object.id === id)?.transform ?? {
          position: [0, 0, 0],
          rotation: upright,
        };
        return poster.map((corner) => {
          const [x, y, z] = rotated(corner, rotation as Quat);
          return [x + position[0], y + position[1], z + position[2]] as Vec3;
        });
      },
    };
    return pictureToFollow(session, isUpright);
  }

  it('is the selected one, or else the newest that can be seen', () => {
    const none = card(4, { image: undefined, selected: true });
    expect(follow([none])).toBeNull();
    expect(follow([card(1), card(2), card(3, { seen: false }), none])?.bounds.min[1]).toBe(2);
    expect(follow([card(1, { selected: true }), card(2)])?.bounds.min[1]).toBe(1);
  });

  it('is looked at from its front, however it is turned', () => {
    const straight = follow([card(1)]);
    expect(straight && exactSide(viewOf(DEFAULT_CAMERA, straight.sheet))).toBe('front');
    const plan = turnedBy(around([1, 0, 0], -Math.PI / 2));
    const level = follow([card(1, plan)]);
    expect(level && exactSide(viewOf(DEFAULT_CAMERA, level.sheet))).toBe('top');
    // Whoever draws something upright does not follow a plan that lies on the ground.
    expect(follow([card(1, plan)], true)).toBeNull();

    for (const angle of [-2, -0.4, 0.3, 1.2, 2.9]) {
      const found = follow([card(1, turnedBy(around([0, 0, 1], angle)))], true);
      if (!found) throw new Error('no picture');
      const camera = viewOf(DEFAULT_CAMERA, found.sheet);
      expect(looksAt(DEFAULT_CAMERA, found.sheet)).toBe(false);
      expect(looksAt(camera, found.sheet)).toBe(true);
      near(cameraBasis(camera).back, rotated([0, -1, 0], around([0, 0, 1], angle)));
    }
  });
});
