/** Where the handles stand that line objects up: beside the box around all of them. */
import type { ChangeKind, CoreSession, ObjectId } from '../session';
import {
  cameraBasis,
  centerOf,
  eyePosition,
  metresPerPixel,
  project,
  type Bounds,
  type ScreenSize,
} from './camera';
import type { AlignHandles, AlignRow, CameraState, ScreenPoint } from './types';
import { moved, normalized, subtract, type Vec3 } from './vectors';

type Axis = 0 | 1 | 2;

/** From an edge of the box to its handles, in CSS pixels. The upright row begins at a corner, too. */
const GAPS = [32, 32, 48] as const;
/** At least this much of it goes away from the picture of the box. */
const LEAST_GAP = 20;
/** The handles are at least this far from each other: as wide as they are. */
const SPACING = 32;
/** Rows that point at the viewer cannot be told apart: less than 20 degrees, as the cosine. */
const HEAD_ON = 0.94;
/** No row goes farther than this to be out of the way of another one, in CSS pixels. */
const FARTHEST = 96;

interface AlignerOptions {
  session: Pick<CoreSession, 'objects' | 'boxToAlign'>;
  camera: () => CameraState;
  /** Always up to date; read again at every use. */
  size: ScreenSize;
  onChange: (handles: AlignHandles | null) => void;
}

export interface Aligner {
  setOn(on: boolean): void;
  isOn(): boolean;
  /** The object that stays where it is; null for the box around all of them. */
  setAnchor(anchor: ObjectId | null): void;
  /** After every change of the document. */
  heard(kind: ChangeKind): void;
  /** The camera has moved. */
  refresh(): void;
}

export function createAligner({ session, camera, size, onChange }: AlignerOptions): Aligner {
  let isOn = false;
  let anchor: ObjectId | null = null;
  /** What is lined up, and the box that does not move. */
  let lined: (Pick<AlignHandles, 'objects' | 'anchor'> & { box: Bounds }) | null = null;
  let isShown = false;
  /** Something is only on its way. The core still answers about everything as it was before. */
  let isPreview = false;

  function refresh() {
    if (!lined && !isShown) return;
    isShown = lined !== null;
    if (!lined) {
      onChange(null);
      return;
    }
    const { box, ...what } = lined;
    onChange({ ...what, ...handlesAround(box, camera(), size) });
  }
  function follow() {
    if (!isOn && !lined) return;
    const objects = session.objects().flatMap(({ id, selected }) => (selected ? [id] : []));
    // One that is not selected any more has nothing to do with the others.
    const stays = anchor !== null && objects.includes(anchor) ? anchor : null;
    const box = isOn ? session.boxToAlign(objects, stays) : null;
    lined = box && { objects, anchor: stays, box };
    refresh();
  }

  return {
    isOn: () => isOn,
    setOn(on) {
      isOn = on;
      follow();
    },
    setAnchor(next) {
      anchor = next;
      follow();
    },
    heard(kind) {
      // An effect may be ready at any time, also in the middle of a drag.
      if (kind !== 'results') isPreview = kind === 'preview';
      if (!isPreview) follow();
    },
    refresh,
  };
}

/** For each axis the edge of the box that is seen best, moved a little away from it. */
export function handlesAround(
  box: Bounds,
  camera: CameraState,
  size: ScreenSize,
): Pick<AlignHandles, 'rows' | 'top'> {
  const top = project(camera, size, topOf(box));
  const rows: AlignRow[] = [];
  for (const axis of [0, 1, 2] as const) {
    const row = rowOf(axis, box, camera, size);
    if (row) rows.push({ axis, places: besideThem(row, rows) });
  }
  return { rows, top };
}

const topOf = (box: Bounds): Vec3 => {
  const [x, y] = centerOf(box);
  return [x, y, box.max[2]];
};

/** One of the four edges that run along an axis; `ways` say on which side of the box it is. */
interface Edge {
  middle: Vec3;
  ways: readonly [Vec3, Vec3];
}

interface Row {
  places: AlignRow['places'];
  /** The way out from the box on the screen, one pixel long. */
  outwards: Flat;
}
interface Flat {
  x: number;
  y: number;
}

/** Around something small there is not enough room for all rows: the later ones go farther out. */
function besideThem({ places, outwards }: Row, others: readonly AlignRow[]): Row['places'] {
  const theirs = others.flatMap((row) => [...row.places]);
  for (let away = 0; ; away += 1) {
    const [low, middle, high] = places.map((place) => shifted(place, outwards, away));
    if (!low || !middle || !high) return places;
    const isFree = [low, middle, high].every((place) =>
      theirs.every((other) => between(place, other) >= SPACING),
    );
    if (isFree || away === FARTHEST) return [low, middle, high];
  }
}

const between = (a: Flat, b: Flat) => Math.hypot(b.x - a.x, b.y - a.y);
const shifted = ({ x, y }: Flat, way: Flat, by: number): ScreenPoint => ({
  x: x + way.x * by,
  y: y + way.y * by,
});

function rowOf(axis: Axis, box: Bounds, camera: CameraState, size: ScreenSize): Row | null {
  const eye = eyePosition(camera);
  const center = centerOf(box);
  const { back } = cameraBasis(camera);
  const towards = camera.flat ? back : normalized(subtract(eye, center));
  if (Math.abs(towards[axis]) > HEAD_ON) return null;
  const edges = outline(axis, box, camera, eye, back);
  const seen = edges.flatMap((edge) => {
    const at = project(camera, size, edge.middle);
    return at ? [{ ...edge, at }] : [];
  });
  // The upright row stands on the left, away from the buttons of the view, the others below the
  // box. Seen exactly from above two edges are equally far down.
  const [edge] = seen.sort(
    (a, b) => (axis === 2 ? 0 : Math.round(b.at.y - a.at.y)) || a.at.x - b.at.x,
  );
  const heart = project(camera, size, center);
  if (!edge || !heart) return null;

  const half = (box.max[axis] - box.min[axis]) / 2;
  const unit: Vec3 = [axis === 0 ? 1 : 0, axis === 1 ? 1 : 0, axis === 2 ? 1 : 0];
  // Seen in perspective its middle is not in the middle of its ends.
  const reach = Math.max(half, metresPerPixel(edge.at.depth, size));
  const [low, high] = [-reach, reach].map((way) =>
    project(camera, size, moved(edge.middle, unit, way)),
  );
  if (!low || !high) return null;
  // From the corner where the rows meet, so that short ones do not cross each other there.
  const isUpwards = low.y >= high.y;
  const [first, last] = isUpwards ? [low, high] : [high, low];
  const length = between(first, last);
  if (length === 0) return null;
  const along = { x: (last.x - first.x) / length, y: (last.y - first.y) / length };

  // Away from the box, both in the scene and on the screen.
  const gap = GAPS[axis] * metresPerPixel(edge.at.depth, size);
  const outside = edge.ways.map((way) => project(camera, size, moved(edge.middle, way, gap)));
  const [away = { x: 0, y: 0 }] = outside
    .flatMap((there) => (there ? [{ x: there.x - edge.at.x, y: there.y - edge.at.y }] : []))
    .sort((a, b) => Math.hypot(b.x, b.y) - Math.hypot(a.x, a.y));
  let outwards = { x: -along.y, y: along.x };
  const side = (edge.at.x - heart.x) * outwards.x + (edge.at.y - heart.y) * outwards.y;
  if (side < 0) outwards = { x: -outwards.x, y: -outwards.y };
  const missing = Math.max(LEAST_GAP - (away.x * outwards.x + away.y * outwards.y), 0);
  const start = shifted(shifted(first, away, 1), outwards, missing);

  const toMiddle = Math.max(between(first, edge.at), SPACING);
  const toEnd = toMiddle + Math.max(between(edge.at, last), SPACING);
  const [middle, end] = [shifted(start, along, toMiddle), shifted(start, along, toEnd)];
  return { outwards, places: isUpwards ? [start, middle, end] : [end, middle, start] };
}

/** Those edges along an axis that lie on the outline of the box as it is seen. */
function outline(axis: Axis, box: Bounds, camera: CameraState, eye: Vec3, back: Vec3): Edge[] {
  const others = ([0, 1, 2] as const).filter((other) => other !== axis) as [Axis, Axis];
  const isSeen = (side: Axis, sign: 1 | -1) => {
    const plane = sign === 1 ? box.max[side] : box.min[side];
    return (camera.flat ? back[side] : eye[side] - plane) * sign > 1e-9;
  };
  const signs = [
    [-1, -1],
    [1, -1],
    [-1, 1],
    [1, 1],
  ] as const;
  return signs.flatMap((pair) => {
    const [a, b] = others;
    if (isSeen(a, pair[0]) === isSeen(b, pair[1])) return [];
    const middle = centerOf(box);
    const ways = others.map((side, index) => {
      const sign = pair[index] ?? 1;
      middle[side] = sign === 1 ? box.max[side] : box.min[side];
      const way: Vec3 = [0, 0, 0];
      way[side] = sign;
      return way;
    });
    return [{ middle, ways: ways as [Vec3, Vec3] }];
  });
}
