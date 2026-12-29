/**
 * When a recorded step counts as done. Wherever the result can be measured the result decides,
 * with room for a hand that is less exact than the author's; otherwise the command does.
 */
import type { Command, ObjectId, ObjectInfo } from '../../session';
import { checks, passes } from '../checks';
import { carriersOf } from '../checks/scene';
import type { CommandCondition, Condition, Facts, Ref, SceneCondition, Where } from '../types';

/** What is done in one step of the lesson. */
export interface Deed {
  /** The last one, when several belong together. */
  command: Command;
  /** The objects that it is about, as far as they existed before. */
  objects: readonly ObjectId[];
  before: Facts;
  after: Facts;
}

/** How a lesson calls the objects of the scene. */
export interface Names {
  refOf: (id: ObjectId) => Ref;
  /** The object and the copies that look like it: any of them will do. */
  alike: (id: ObjectId) => Ref[];
}

type Measured = 'size' | 'place' | 'turn';
/** What a command is there for. That something also moves while it is resized does not count. */
const purposes: Partial<Record<Command['name'], readonly Measured[]>> = {
  'object.move': ['place'],
  'object.setPosition': ['place'],
  'object.dropToGround': ['place'],
  'object.placeOn': ['place', 'turn'],
  'object.align': ['place'],
  'object.distribute': ['place'],
  'object.resize': ['size'],
  'object.setSize': ['size'],
  'object.rotate': ['turn'],
  'object.setRotation': ['turn'],
  'object.setTransform': ['size', 'place', 'turn'],
};
export const purposeOf = ({ name }: Command): readonly Measured[] => purposes[name] ?? [];

/** More objects than this are too much to measure one by one. */
const MOST_OBJECTS = 4;
/** Nobody sees a smaller difference in size. */
const SAME_SIZE = 1.02;

const between = (low: number, high: number) => ({ between: [rounded(low), rounded(high)] as Pair });
type Pair = [number, number];
const rounded = (value: number) => Number(value.toPrecision(3));

export function conditionFor(deed: Deed, names: Names): Condition {
  const measured = join([...ofObjects(deed, names), ...ofEditing(deed, names)]);
  // What already holds would end the step before it has begun.
  if (measured && !holds(measured, deed, 'before') && holds(measured, deed, 'after')) {
    return measured;
  }
  return ofCommand(deed.command, names);

  function holds(condition: Condition, { before, after }: Deed, at: 'before' | 'after'): boolean {
    if (condition.type === 'all') return condition.of.every((part) => holds(part, deed, at));
    if (condition.type !== 'scene') return false;
    const now = at === 'before' ? before : after;
    const find = (ref?: Ref) => now.objects.find(({ id }) => names.refOf(id) === ref) ?? null;
    const [target, other] = [find(condition.target), find(condition.other)];
    const values = checks.scene[condition.check]?.measure({ now, before, target, other });
    if (!values) return false;
    return Object.entries(condition.where).every(([field, test]) =>
      passes(values[field] ?? null, test),
    );
  }
}

function join(parts: SceneCondition[]): Condition | null {
  const [first] = parts;
  if (!first) return null;
  return parts.length === 1 ? first : { type: 'all', of: parts };
}

const scene = (check: string, target: Ref, where: Where, other?: Ref): SceneCondition[] =>
  Object.keys(where).length === 0
    ? []
    : [{ type: 'scene', check, target, ...(other && { other }), where }];

function ofObjects(deed: Deed, { refOf }: Names): SceneCondition[] {
  const { command, objects, before, after } = deed;
  if (objects.length > MOST_OBJECTS) return [];
  if (command.name === 'object.delete') {
    return objects.flatMap((id) => scene('object.exists', refOf(id), { exists: { eq: false } }));
  }
  if (command.name === 'selection.set') {
    return objects.flatMap((id) => scene('object.selected', refOf(id), { selected: { eq: true } }));
  }
  if (command.name === 'object.setMaterial') {
    return objects.flatMap((id) => scene('object.look', refOf(id), lookOf(id, before, after)));
  }
  const purpose = purposeOf(command);
  return objects.flatMap((id) => {
    const [old, now] = [before, after].map((facts) => facts.objects.find((it) => it.id === id));
    if (!old || !now) return [];
    const parts: SceneCondition[] = [];
    if (purpose.includes('size')) {
      const { z, ...sides } = sizesOf(old, now);
      const above = z && objectThatIsReached(old, now, after);
      parts.push(...scene('object.size', refOf(id), { ...sides, ...(z && !above && { z }) }));
      if (above) {
        const room = Math.max(now.boundsMax[2] * 0.07, 0.02);
        const where = { gap: between(-room, room) };
        parts.push(...scene('object.gap', refOf(above.id), where, refOf(id)));
      }
    }
    if (purpose.includes('place')) {
      const carried = objects.length === 1 ? objectThatIsCarried(deed) : null;
      if (carried) {
        const where = { corners: { gt: carried.corners } };
        parts.push(...scene('object.support', refOf(carried.object.id), where));
      } else parts.push(...scene('object.place', refOf(id), placesOf(old, now)));
    }
    if (purpose.includes('turn')) {
      const target = now;
      const values = checks.scene['object.turn']?.measure({
        now: after,
        before,
        target,
        other: null,
      });
      const angle = Number(values?.angle ?? 0);
      const where: Where = angle > 0.01 ? { angle: between(angle * 0.7, angle * 1.3) } : {};
      parts.push(...scene('object.turn', refOf(id), where));
    }
    return parts;
  });
}

const axes = ['x', 'y', 'z'] as const;

/** At most half or double, and never as far as the old size. */
function sizesOf(old: ObjectInfo, now: ObjectInfo): Where {
  const where: Where = {};
  axes.forEach((axis, index) => {
    const [from = 0, to = 0] = [old.size[index], now.size[index]];
    if (from <= 0 || to <= 0) return;
    const times = Math.max(from / to, to / from);
    const room = Math.min(Math.sqrt(times), 2);
    if (times > SAME_SIZE) where[axis] = between(to / room, to * room);
  });
  return where;
}

/** Only the directions in which it has really moved. */
function placesOf(old: ObjectInfo, now: ObjectInfo): Where {
  const measure = ({ transform, boundsMin }: ObjectInfo) => {
    const [x, y] = transform.position;
    return { x, y, bottom: boundsMin[2] };
  };
  const [from, to] = [measure(old), measure(now)];
  const room = 0.15 * Math.hypot(to.x - from.x, to.y - from.y, to.bottom - from.bottom);
  const where: Where = {};
  for (const axis of ['x', 'y', 'bottom'] as const) {
    if (Math.abs(to[axis] - from[axis]) > room)
      where[axis] = between(to[axis] - room, to[axis] + room);
  }
  return where;
}

/** What makes the new look a different one: that it shines, for example, and not in which colour. */
function lookOf(id: ObjectId, before: Facts, after: Facts): Where {
  const [from, to] = [before, after].map((now) => {
    const target = now.objects.find((object) => object.id === id) ?? null;
    return checks.scene['object.look']?.measure({ now, before, target, other: null });
  });
  if (!from || !to || to.changed !== true) return {};
  if (to.painted !== true) return { painted: { eq: false } };
  // Whichever picture it is: bricks or boards, a wall is a wall.
  if (to.pictured === true && from.pictured !== true) return { pictured: { eq: true } };
  const where: Where = {};
  for (const part of ['metallic', 'glow', 'transparency'] as const) {
    const [was, is] = [Number(from[part]), Number(to[part])];
    if (is > was + 0.1) where[part] = { gt: rounded((was + is) / 2) };
  }
  return Object.keys(where).length > 0 ? where : { changed: { eq: true } };
}

/** Something in the air that it now ends at exactly, like the leg that is to stand under a table. */
function objectThatIsReached(old: ObjectInfo, now: ObjectInfo, { objects }: Facts) {
  const [before, top] = [old.boundsMax[2], now.boundsMax[2]];
  const close = Math.max(top * 1e-3, 1e-5);
  const found = objects.find(
    ({ id, visible, boundsMin: [, , bottom] }) =>
      id !== now.id && visible && bottom > close && Math.abs(bottom - top) <= close,
  );
  return found && Math.abs(before - top) > top * 0.07 ? found : null;
}

/** What it now stands under, in a corner that was free, and how many were taken before. */
export function objectThatIsCarried({ objects: [id], before, after }: Deed) {
  const cornersOf = (object: ObjectInfo, { objects }: Facts) =>
    new Set(carriersOf(object, objects).map(String)).size;
  for (const object of after.objects) {
    const old = before.objects.find((it) => it.id === object.id);
    // On the ground nothing stands below it.
    if (!old || object.id === id || object.boundsMin[2] < 0.01) continue;
    const corners = cornersOf(old, before);
    if (cornersOf(object, after) > corners) return { object, corners };
  }
  return null;
}

/** For the points, edges and faces of one object. */
function ofEditing({ command, before, after }: Deed, { refOf }: Names): SceneCondition[] {
  const { name } = command;
  const edited = after.edit ?? before.edit;
  if (!edited || !/^(edit|mesh)\./.test(name)) return [];
  const target = refOf(edited.object);
  if (name === 'edit.start' || name === 'edit.stop') {
    return scene('edit.mode', target, { editing: { eq: name === 'edit.start' } });
  }
  if (!after.edit || name === 'edit.setMirror') return [];
  const { kind, selected } = after.edit;
  if (name.startsWith('edit.') && selected === 0) {
    return scene('edit.mode', target, { kind: { eq: kind } });
  }

  const [old, now] = [before, after].map(({ objects }) =>
    objects.find(({ id }) => id === edited.object),
  );
  if (!old || !now) return [];
  if (name.startsWith('mesh.')) {
    const sizes = sizesOf(old, now);
    if (Object.keys(sizes).length > 0) return scene('object.size', target, sizes);
  }
  const measure = (facts: Facts, object: ObjectInfo) =>
    checks.scene['edit.selection']?.measure({ now: facts, before, target: object, other: null });
  const [from, to] = [measure(before, old), measure(after, now)];
  if (!to || selected === 0) return [];
  const where: Where = {
    kind: { eq: kind },
    count: selected > 4 ? between(selected * 0.8, selected * 1.25) : { eq: selected },
  };
  for (const field of ['up', 'height', 'share'] as const) {
    const [was, is] = [Number(from?.[field] ?? NaN), Number(to[field])];
    // How wide a face is does not matter for finding it.
    if (name.startsWith('edit.')) {
      if (field !== 'share') where[field] = between(is - 0.1, is + 0.1);
    } else if (Math.abs(is - was) > 0.02) {
      // Less room on the way back to where it was before.
      const way = Math.abs(is - was);
      const [near, far] = [Math.min(way / 2, Math.max(0.1, way * 0.3)), Math.max(0.2, way * 0.3)];
      where[field] = is > was ? between(is - near, is + far) : between(is - far, is + near);
    }
  }
  return scene('edit.selection', target, where);
}

/** Free words, and what is only there for a program that repeats the command. */
const ignored = new Set(['text', 'data', 'clip', 'linked']);

/** Numbers do not count: nobody hits the same ones. */
function ofCommand({ name, params }: Command, { refOf, alike }: Names): CommandCondition {
  const where: Where = {};
  for (const [key, value] of Object.entries<unknown>(params)) {
    if (ignored.has(key)) continue;
    if (key === 'objects' && Array.isArray(value)) {
      const refs = value.flatMap((id) => (typeof id === 'number' ? alike(id) : []));
      const [first, ...others] = new Set(refs);
      if (first) where[key] = others.length > 0 ? { in: [first, ...others] } : { eq: first };
    } else if (isObjectKey(key) && typeof value === 'number') where[key] = { eq: refOf(value) };
    else if (key === 'shape') where['shape.kind'] = { eq: (value as { kind: string }).kind };
    // Pulled out or pushed in.
    else if (key === 'distance') where[key] = Number(value) < 0 ? { lt: 0 } : { gt: 0 };
    else if (typeof value === 'string' || typeof value === 'boolean') where[key] = { eq: value };
  }
  return { type: 'command', name, ...(Object.keys(where).length > 0 && { where }) };
}

/** Parameters that name one object. A group has no name that lessons know. */
export const isObjectKey = (key: string) => ['object', 'into', 'to', 'axesOf'].includes(key);
