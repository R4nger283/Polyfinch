import { describe, expect, it } from 'vitest';
import type { Command } from '../../session';
import type { CameraState } from '../../viewport';
import { editInfo, objectInfo } from '../../viewport/testing';
import { rules, type Happening, type Scene, type World } from './rules';

const camera: CameraState = { target: [0, 0, 0], distance: 6, yaw: 0.6, pitch: 0.5, flat: false };
const cube = objectInfo(1, {
  ...{ selected: true, size: [1, 1, 1], faceCount: 6 },
  ...{ boundsMin: [-0.5, -0.5, 0], boundsMax: [0.5, 0.5, 1] },
});
const world = (change: Partial<World> = {}): World => ({
  ...{ objects: [cube], edit: null, tool: 'move', camera, size: { width: 900, height: 600 } },
  settings: { snapping: false, soft: false, lengthUnit: 'auto' },
  leftOn: { snapping: false, soft: false },
  isInsideOut: () => false,
  isInsideModel: () => false,
  ...change,
});
type Step = Extract<Happening, { kind: 'step' }>;
const step = (command: Command, change: Partial<Step> = {}): Step => ({
  ...{ kind: 'step', how: 'execute', isTyped: false, before: world() },
  command,
  ...change,
});
const rest: Happening = { kind: 'rest' };

describe('lost', () => {
  it('comes when nothing of the model is in the picture', () => {
    const away = world({ camera: { ...camera, target: [40, 0, 0] } });
    expect(rules.lost(rest, away)).toMatchObject({ text: 'outOfView', solve: 'showAll' });
    // Too far away to recognise anything.
    const far = world({ camera: { ...camera, distance: 2000 } });
    const tip = rules.lost(rest, far);
    expect(tip?.text).toBe('outOfView');
    expect(tip?.holds?.(far)).toBe(true);
    expect(tip?.holds?.(world())).toBe(false);
  });

  it('comes when everything is hidden, and goes when something is not', () => {
    const hidden = world({ objects: [{ ...cube, visible: false }] });
    const tip = rules.lost(rest, hidden);
    expect(tip).toMatchObject({ text: 'allHidden', solve: 'showHidden' });
    expect(tip?.holds?.(hidden)).toBe(true);
    expect(tip?.holds?.(world())).toBe(false);
  });

  it('explains the pink view when the eye has got into a model', () => {
    const inside = world({ isInsideModel: () => true });
    const tip = rules.lost(rest, inside);
    expect(tip).toMatchObject({ text: 'insideModel', solve: 'showAll' });
    expect(tip?.holds?.(inside)).toBe(true);
    expect(tip?.holds?.(world())).toBe(false);
  });

  it('does not come while a part of the model can be seen, or for an empty scene', () => {
    expect(rules.lost(rest, world())).toBeNull();
    const beside = objectInfo(2, { boundsMin: [90, 0, 0], boundsMax: [91, 1, 1] });
    expect(rules.lost(rest, world({ objects: [beside, cube] }))).toBeNull();
    expect(rules.lost(rest, world({ objects: [beside, { ...cube, visible: false }] }))?.text).toBe(
      'outOfView',
    );
    expect(rules.lost(rest, world({ objects: [] }))).toBeNull();
    // From the inside of a room, and before the view has a size.
    expect(rules.lost(rest, world({ camera: { ...camera, distance: 0.1 } }))).toBeNull();
    const away = { camera: { ...camera, target: [40, 0, 0] } satisfies CameraState };
    expect(rules.lost(rest, world({ ...away, size: { width: 0, height: 0 } }))).toBeNull();
  });
});

describe('drag', () => {
  const box = (misses: number, before: Scene = world()): Happening => ({
    ...{ kind: 'box', misses, before },
  });
  const nothing = [{ ...cube, selected: false }];

  it('says that nothing is selected', () => {
    const tip = rules.drag(box(1), world({ tool: 'rotate', objects: nothing }));
    expect(tip).toEqual({ text: 'dragObject', about: 'rotate' });
    const edit = editInfo({ selected: 0 });
    for (const tool of ['extrude', 'inset', 'bevel', 'slide'] as const) {
      const about = { text: 'dragPart', about: tool };
      expect(rules.drag(box(1), world({ tool, edit }))).toEqual(about);
    }
  });

  it('shows where to take hold when the box has changed nothing', () => {
    expect(rules.drag(box(0), world({ tool: 'rotate' }))?.text).toBe('dragRing');
    expect(rules.drag(box(0), world({ tool: 'resize' }))?.text).toBe('dragCube');
    // This box was meant as one: something else is selected now.
    const before = world({ objects: nothing });
    expect(rules.drag(box(0, before), world({ tool: 'rotate' }))).toBeNull();
  });

  it('speaks of turning the view only after a second box that caught nothing', () => {
    const empty = { objects: nothing };
    expect(rules.drag(box(1), world(empty))).toBeNull();
    expect(rules.drag(box(2), world(empty))).toEqual({ text: 'dragView' });
    expect(rules.drag(box(2), world({ ...empty, tool: null }))).toEqual({ text: 'dragView' });
  });

  it('leaves tools alone that need no selection, and empty scenes', () => {
    for (const tool of ['measure', 'cutLoop'] as const) {
      expect(rules.drag(box(3), world({ tool, objects: nothing }))).toBeNull();
    }
    expect(rules.drag(box(1), world({ tool: 'rotate', objects: [] }))).toBeNull();
  });
});

describe('parts', () => {
  const clicked = (times: number): Happening => ({ kind: 'clickedAgain', times });

  it('comes after a double click on a selected object', () => {
    expect(rules.parts(clicked(3), world())).toEqual({ text: 'parts', solve: 'editMode' });
  });

  it('does not come for fewer clicks, several objects, a picture or while editing', () => {
    expect(rules.parts(clicked(2), world())).toBeNull();
    expect(rules.parts(clicked(5), world({ objects: [cube, { ...cube, id: 2 }] }))).toBeNull();
    expect(rules.parts(clicked(5), world({ objects: [] }))).toBeNull();
    expect(rules.parts(clicked(5), world({ edit: editInfo() }))).toBeNull();
    const image = {} as NonNullable<(typeof cube)['image']>;
    expect(rules.parts(clicked(5), world({ objects: [{ ...cube, image }] }))).toBeNull();
  });
});

describe('deleted', () => {
  const deleteObjects: Command = { name: 'object.delete', params: { objects: [1] } };
  const many = world({ objects: [1, 2, 3, 4].map((id) => ({ ...cube, id })) });

  it('comes when many objects or most of the faces are gone', () => {
    const tip = rules.deleted(step(deleteObjects, { before: many }), world());
    expect(tip).toEqual({ text: 'deleted', solve: 'undo' });
    const faces = step(
      { name: 'mesh.delete', params: {} },
      { before: { ...many, edit: editInfo() } },
    );
    expect(rules.deleted(faces, world({ edit: editInfo({ faces: 2 }) }))?.solve).toBe('undo');
  });

  it('does not come for one object, for a few faces or for other steps', () => {
    expect(rules.deleted(step(deleteObjects), world({ objects: [] }))).toBeNull();
    // A corner of a cube takes three of the six faces along.
    const corner = step(
      { name: 'mesh.delete', params: {} },
      { before: { ...many, edit: editInfo() } },
    );
    expect(rules.deleted(corner, world({ edit: editInfo({ faces: 3 }) }))).toBeNull();
    const join: Command = { name: 'object.join', params: { objects: [1, 2, 3, 4], into: 1 } };
    expect(rules.deleted(step(join, { before: many }), world())).toBeNull();
  });
});

describe('shortPull', () => {
  const before = world({ edit: editInfo() });
  const pull = (distance: number, change: Partial<Step> = {}) => {
    const command: Command = { name: 'mesh.extrude', params: { distance } };
    return rules.shortPull(step(command, { how: 'commit', before, ...change }), before);
  };

  it('comes when a face has moved by a few pixels, also inwards', () => {
    expect(pull(0.01)).toEqual({ text: 'shortPull', length: 0.01, solve: 'undo' });
    expect(pull(-0.01)?.length).toBe(0.01);
  });

  it('does not come for a real pull, a typed one or one from the panel', () => {
    expect(pull(0.3)).toBeNull();
    expect(pull(0.01, { isTyped: true })).toBeNull();
    expect(pull(0.01, { how: 'adjust' })).toBeNull();
    // An edge has no face below it that could end up twice.
    const edge = { ...before, edit: editInfo({ kind: 'edges', selectedFaces: 0 }) };
    expect(pull(0.01, { before: edge })).toBeNull();
  });

  it('looks at the screen: close up, a centimetre is a real pull', () => {
    const near = world({ ...before, camera: { ...camera, target: [0, 0, 1], distance: 0.2 } });
    const command: Command = { name: 'mesh.extrude', params: { distance: 0.01 } };
    expect(rules.shortPull(step(command, { how: 'commit', before }), near)).toBeNull();
  });
});

describe('huge', () => {
  const setSize: Command = { name: 'object.setSize', params: { object: 1, size: [20, 1, 1] } };
  const sized = (width: number, change: Partial<World> = {}) =>
    world({ objects: [{ ...cube, size: [width, 1, 1] }], ...change });

  it('comes when a typed number makes metres out of millimetres', () => {
    const tip = { text: 'huge', length: 20, solve: 'settings' };
    expect(rules.huge(step(setSize), sized(20))).toEqual(tip);
    const add: Command = {
      name: 'object.add',
      params: { shape: { kind: 'cube', size: 20 }, position: [0, 0, 0] },
    };
    expect(rules.huge(step(add, { how: 'adjust' }), sized(20))).toEqual(tip);
  });

  it('does not come for sizes that make sense, or with a unit of their own choice', () => {
    expect(rules.huge(step(setSize), sized(5))).toBeNull();
    expect(rules.huge(step(setSize, { before: sized(8) }), sized(20))).toBeNull();
    for (const lengthUnit of ['mm', 'cm'] as const) {
      const settings = { snapping: false, soft: false, lengthUnit };
      expect(rules.huge(step(setSize), sized(20, { settings }))).toBeNull();
    }
  });

  it('does not come for what was dragged or is new', () => {
    const resize = {
      name: 'object.resize',
      params: { objects: [1], factor: [20, 1, 1], pivot: [0, 0, 0] },
    } satisfies Command;
    expect(rules.huge(step(resize, { how: 'commit' }), sized(20))).toBeNull();
    expect(rules.huge(step(resize, { how: 'commit', isTyped: true }), sized(20))?.text).toBe(
      'huge',
    );
    expect(rules.huge(step(setSize, { before: world({ objects: [] }) }), sized(20))).toBeNull();
  });
});

describe('leftOn', () => {
  const settings = { snapping: true, soft: true, lengthUnit: 'auto' } as const;
  const leftOn = { snapping: true, soft: true };
  const move: Command = { name: 'object.move', params: { objects: [1], offset: [1, 0, 0] } };
  const pull: Command = {
    name: 'mesh.move',
    params: { offset: [1, 0, 0], soft: { radius: 1 } },
  };
  const dragged = { how: 'commit' } as const;

  it('comes when something jumps or comes along because of last time', () => {
    const snapped = rules.leftOn(step(move, dragged), world({ settings, leftOn }));
    expect(snapped).toMatchObject({ text: 'snapLeftOn', solve: 'snap' });
    expect(snapped?.holds?.(world({ settings }))).toBe(true);
    expect(snapped?.holds?.(world())).toBe(false);
    expect(rules.leftOn(step(pull, dragged), world({ settings, leftOn }))?.solve).toBe('soft');
  });

  it('does not come for what was switched on just now, for typed values or without a drag', () => {
    const now = world({ settings });
    expect(rules.leftOn(step(move, dragged), now)).toBeNull();
    expect(rules.leftOn(step(pull, dragged), now)).toBeNull();
    const old = world({ settings, leftOn });
    expect(rules.leftOn(step(move), old)).toBeNull();
    expect(rules.leftOn(step(move, { ...dragged, isTyped: true }), old)).toBeNull();
  });
});

describe('insideOut', () => {
  const start: Command = { name: 'edit.start', params: { object: 1, kind: 'faces' } };
  const wrong = { edit: editInfo(), isInsideOut: () => true };

  it('comes when a closed body that looks inwards is edited', () => {
    expect(rules.insideOut(step(start), world(wrong))).toEqual({
      ...{ text: 'insideOut', solve: 'fixFacing' },
    });
  });

  it('does not come for sound bodies, open surfaces or later steps', () => {
    expect(rules.insideOut(step(start), world({ edit: editInfo() }))).toBeNull();
    const open = { ...wrong, edit: editInfo({ openEdges: 4 }) };
    expect(rules.insideOut(step(start), world(open))).toBeNull();
    const flip: Command = { name: 'mesh.flip', params: {} };
    expect(rules.insideOut(step(flip), world(wrong))).toBeNull();
  });
});
