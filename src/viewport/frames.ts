/**
 * Around which place and along which axes the transform tools work: what the user has chosen,
 * turned into the place and the directions of the handles, and into parameters for the core.
 */
import type { Axes, CommandParams, GroupId, GroupInfo, ObjectId, ObjectInfo } from '../session';
import type { TransformTarget } from './handles';
import type { ToolFrames, TransformTool } from './types';
import { WORLD_AXES, rotated, type Quat, type Vec3 } from './vectors';

export type Directions = readonly [Vec3, Vec3, Vec3];

export interface Frame {
  /** Where the handles point to. */
  axes: Directions;
  /** The same for a command about whole objects; parts have no such parameters. */
  params: Pick<CommandParams<'object.rotate'>, 'around' | 'axes' | 'axesOf'>;
}

/** The very same `WORLD_AXES` for an object that is not turned. */
export function directionsOf(rotation: Quat): Directions {
  if (rotation[0] === 0 && rotation[1] === 0 && rotation[2] === 0) return WORLD_AXES;
  const [x, y, z] = WORLD_AXES;
  return [rotated(x, rotation), rotated(y, rotation), rotated(z, rotation)];
}

export interface FramedScene {
  objects: readonly ObjectInfo[];
  /** Asked for only when it matters. */
  groups: () => readonly GroupInfo[];
  /** The object whose parts are meant, if the target has no objects. */
  edited: ObjectId | null;
}

/** The target of a tool with the handles where and as the user wants them. */
export function framed(
  target: TransformTarget,
  tool: TransformTool,
  frames: ToolFrames,
  scene: FramedScene,
): TransformTarget {
  if (target.objects === null) return framedParts(target, tool, frames, scene);
  const followers = followersIn(scene.objects);
  const ids = new Set(target.objects);
  const chosen = scene.objects.filter(({ id }) => ids.has(id));
  const [reference] = leadersOf(withFollowers(chosen, followers));
  if (!reference) return target;
  const directions = directionsOf(reference.transform.rotation);
  if (tool === 'move') {
    return frames.move.axes === 'own' ? withFrame(target, directions) : target;
  }

  const isSingle = chosen.length === 1;
  const { axes, around: wanted } = frames[tool];
  // One object stands on its origin, so that is what stays in place.
  const around = wanted === 'base' && isSingle ? 'origins' : wanted;
  const units =
    around === 'origins'
      ? unitsOf(chosen, scene.objects, scene.groups()).map((it) => withFollowers(it, followers))
      : [];
  const [place, aroundParams] = placeOf(target.center, around, units);
  // Rings stand where things turn around. The cubes for resizing always stand in the middle.
  const pivot = tool === 'rotate' ? 'center' : 'base';
  const frame = (along: Directions, axesParams: Frame['params']): TransformTarget => ({
    ...target,
    ...(place && { [pivot]: place }),
    frame: { axes: along, params: { ...aroundParams, ...axesParams } },
  });

  const params = axes === usualAxes[tool] ? {} : { axes };
  if (axes === 'world') return frame(WORLD_AXES, params);
  if (isSingle) return frame(directions, params);
  if (units.length > 1) {
    // Each along its own. The handles show those of the first one; a group that turns as a whole
    // has none.
    const unit = units.find((it) => it.includes(reference)) ?? [];
    const isGroup = tool === 'rotate' && leadersOf(unit).length > 1;
    return frame(isGroup ? WORLD_AXES : directions, params);
  }
  // Together, as one body: along the axes of one of them, unless all have the same.
  const areAlike = tool === 'resize' && target.ownAxes !== null;
  return frame(directions, areAlike ? params : { axesOf: reference.id });
}

/** What the core takes when nothing is said. */
const usualAxes: Record<'rotate' | 'resize', Axes> = { rotate: 'world', resize: 'own' };

/** The place that stays, if there is one that is not usual, and how to tell the core. */
function placeOf(
  middle: Vec3,
  around: ToolFrames['resize']['around'],
  units: readonly (readonly ObjectInfo[])[],
): [Vec3 | null, Frame['params']] {
  if (around === 'base') return [null, {}];
  if (around === 'middle') return [middle, { around }];
  const [unit = [], ...others] = units;
  // Each around its own, so there is no single place that would be right.
  if (others.length > 0) return [null, { around }];
  const [leader, ...more] = leadersOf(unit);
  if (leader && more.length === 0) return [[...leader.transform.position], { around }];
  // A whole group has no origin. The place is handed over, so that it is exactly this one.
  return [baseOf(unit), {}];
}

/** Parts turn around any place and any line, but stretch only along the axes of their object. */
function framedParts(
  target: TransformTarget,
  tool: TransformTool,
  frames: ToolFrames,
  { objects, edited }: FramedScene,
): TransformTarget {
  const owner = objects.find(({ id }) => id === edited);
  if (!owner) return target;
  const { position, rotation } = owner.transform;
  const isAroundOrigin = tool !== 'move' && frames[tool].around === 'origins';
  if (tool === 'resize') return isAroundOrigin ? { ...target, base: [...position] } : target;
  const placed: TransformTarget = isAroundOrigin ? { ...target, center: [...position] } : target;
  return frames[tool].axes === 'own' ? withFrame(placed, directionsOf(rotation)) : placed;
}

const withFrame = (target: TransformTarget, axes: Directions): TransformTarget => ({
  ...target,
  frame: { axes, params: {} },
});

/** Those that follow no other one of them. */
function leadersOf(unit: readonly ObjectInfo[]): ObjectInfo[] {
  const ids = new Set(unit.map(({ id }) => id));
  return unit.filter(({ follows }) => follows === null || !ids.has(follows));
}

/** Middle of the ground side of all of them, like the origin of a shape. */
function baseOf(unit: readonly ObjectInfo[]): Vec3 {
  const least = (axis: 0 | 1 | 2) => Math.min(...unit.map(({ boundsMin }) => boundsMin[axis]));
  const most = (axis: 0 | 1 | 2) => Math.max(...unit.map(({ boundsMax }) => boundsMax[axis]));
  return [(least(0) + most(0)) / 2, (least(1) + most(1)) / 2, least(2)];
}

type Followers = ReadonlyMap<ObjectId, readonly ObjectInfo[]>;

function followersIn(objects: readonly ObjectInfo[]): Followers {
  const followers = new Map<ObjectId, ObjectInfo[]>();
  for (const object of objects) {
    if (object.follows === null) continue;
    const others = followers.get(object.follows);
    if (others) others.push(object);
    else followers.set(object.follows, [object]);
  }
  return followers;
}

function withFollowers(unit: readonly ObjectInfo[], followers: Followers): readonly ObjectInfo[] {
  if (followers.size === 0) return unit;
  // Grows while it is being walked through: followers can have followers.
  const all = new Set(unit);
  for (const { id } of all) followers.get(id)?.forEach((object) => all.add(object));
  return [...all];
}

/**
 * What turns or stretches as one: a whole group, and an object with what follows it. The core
 * decides for itself (`units` in `relations.rs`); here it is only about where the handles stand.
 */
export function unitsOf(
  chosen: readonly ObjectInfo[],
  objects: readonly ObjectInfo[],
  groups: readonly GroupInfo[],
): ObjectInfo[][] {
  const ids = new Set(chosen.map(({ id }) => id));
  const parentOf = new Map(groups.map(({ id, parent }) => [id, parent]));
  /** The innermost first. */
  const groupsAround = ({ group }: ObjectInfo): GroupId[] => {
    const around: GroupId[] = [];
    for (let id = group; id !== null; id = parentOf.get(id) ?? null) around.push(id);
    return around;
  };
  // Hidden objects cannot be selected, so nobody misses them.
  const missing = objects.filter(({ id, visible }) => visible && !ids.has(id));
  const incomplete = new Set(missing.flatMap(groupsAround));

  const unitOf = new Map(chosen.map((object) => [object.id, [object]]));
  const join = (a: ObjectId, b: ObjectId) => {
    const [unit, other] = [unitOf.get(a), unitOf.get(b)];
    if (!unit || !other || unit === other) return;
    unit.push(...other);
    for (const { id } of other) unitOf.set(id, unit);
  };
  const leaderOf = new Map(objects.map(({ id, follows }) => [id, follows]));
  const firstIn = new Map<GroupId, ObjectId>();
  for (const object of chosen) {
    const group = groupsAround(object).findLast((id) => !incomplete.has(id));
    if (group !== undefined) {
      if (!firstIn.has(group)) firstIn.set(group, object.id);
      join(firstIn.get(group) ?? object.id, object.id);
    }
    let leader = object.follows;
    while (leader !== null && !ids.has(leader)) leader = leaderOf.get(leader) ?? null;
    if (leader !== null) join(leader, object.id);
  }
  return [...new Set(unitOf.values())];
}
