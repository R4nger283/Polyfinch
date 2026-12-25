import type { EditInfo, ObjectInfo } from '../session';

/** An object for unit tests. Its mesh has the id of the object plus 100, unless told otherwise. */
export const objectInfo = (id: number, change: Partial<ObjectInfo> = {}): ObjectInfo => ({
  id,
  name: { key: 'shape.cube', custom: null, number: 1 },
  meshId: id + 100,
  shapeId: change.meshId ?? id + 100,
  sourceId: id + 100,
  sourceMin: [0, 0, 0],
  sourceMax: [1, 1, 0],
  modifiers: [],
  ...{ hole: false, role: 'solid', uncut: null },
  transform: { position: [0, 0, 0], rotation: [0, 0, 0, 1], scale: [1, 1, 1] },
  degrees: [0, 0, 0],
  ...{ visible: true, seen: change.visible ?? true },
  selected: false,
  group: null,
  follows: null,
  pointCount: 3,
  faceCount: 1,
  triangleCount: 1,
  size: [1, 1, 0],
  localMin: [0, 0, 0],
  localMax: [1, 1, 0],
  boundsMin: [0, 0, 0],
  boundsMax: [1, 1, 0],
  ...change,
});

/** One face of object 1 is selected, the top of a cube of one metre. */
export const editInfo = (change: Partial<EditInfo> = {}): EditInfo => ({
  ...{ object: 1, kind: 'faces', selected: 1, selectedPoints: 4, selectedFaces: 1 },
  ...{ points: 8, edges: 12, faces: 6, openEdges: 0, sharpEdges: 0 },
  middle: [0, 0, 1],
  boundsMin: [-0.5, -0.5, 1],
  boundsMax: [0.5, 0.5, 1],
  direction: [0, 0, 1],
  mirror: false,
  ...change,
});
