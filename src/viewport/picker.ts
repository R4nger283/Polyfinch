/** Choosing points, edges and faces of the object that is being edited. */
import type { CoreSession, CutHit, Elements, Ray } from '../session';
import { rayThrough, type ScreenSize } from './camera';
import type { Modifiers } from './gestures';
import { boxMode, clickMode, type SelectionMode } from './selection';
import { reachOf, sightOf } from './sight';
import type { CameraState, ScreenPoint } from './types';
import type { Vec3 } from './vectors';

export interface ElementPickerOptions {
  session: CoreSession;
  camera: () => CameraState;
  size: ScreenSize;
  /** Whether the surfaces can be seen through, so that parts behind them can be chosen too. */
  isThrough: () => boolean;
}

/** All methods only make sense while an object is being edited; otherwise they do nothing. */
export interface ElementPicker {
  click(point: ScreenPoint, modifiers: Modifiers): void;
  /** The line of edges or points, or the row of faces, that runs through a place. */
  loop(point: ScreenPoint, modifiers: Modifiers): void;
  /** Where a cut that begins there would run. */
  cut(point: ScreenPoint): CutHit | null;
  box(corners: readonly [Ray, Ray, Ray, Ray], modifiers: Modifiers): void;
  /**
   * For dragging parts themselves and not only their handles: selects what is there, unless it is
   * selected already, and says where it was taken. Null when nothing is there.
   */
  take(point: ScreenPoint): Vec3 | null;
}

/** How far beside a point or an edge a click may be, in CSS pixels. */
const REACH = 10;

export function createElementPicker(options: ElementPickerOptions): ElementPicker {
  const { session, camera, size, isThrough } = options;

  const sight = () => sightOf(camera(), isThrough());
  const rayAt = (point: ScreenPoint) => rayThrough(camera(), point, size);
  const reach = () => reachOf(camera(), size, REACH);
  const find = (point: ScreenPoint) => {
    const edited = session.editInfo();
    return edited && session.elementQuery(rayAt(point), edited.kind, reach(), sight());
  };
  const select = (elements: Elements, how: SelectionMode) => {
    session.execute({ name: 'edit.select', params: { elements, how } });
  };
  /** Nothing was there. Missing something while adding must not lose the others. */
  const selectNothing = (how: SelectionMode) => {
    if (how === 'replace' && session.editInfo()?.selected) {
      session.execute({ name: 'edit.selectBy', params: { by: 'nothing' } });
    }
  };

  return {
    click(point, modifiers) {
      const how = clickMode(modifiers);
      const hit = find(point);
      if (hit) select(hit.elements, how);
      else selectNothing(how);
    },
    loop(point, modifiers) {
      const edited = session.editInfo();
      const hit = edited && session.loopQuery(rayAt(point), edited.kind, reach(), sight());
      if (!hit) return;
      // Not one by one: the two clicks before this have already changed the first of them.
      const others = hit.selected ? 'remove' : 'add';
      select(hit.elements, clickMode(modifiers) === 'replace' ? 'replace' : others);
    },
    cut: (point) => (session.editInfo() ? session.cutQuery(rayAt(point), reach(), sight()) : null),
    box(corners, modifiers) {
      const edited = session.editInfo();
      if (!edited) return;
      const how = boxMode(modifiers);
      const elements = session.elementsInBox(corners, edited.kind, sight());
      if (countOf(elements) > 0) select(elements, how);
      else selectNothing(how);
    },
    take(point) {
      const hit = find(point);
      if (!hit) return null;
      // The mirror image of something selected: its side takes over, along with all the others.
      if (!hit.leads) select(hit.elements, hit.selected ? 'add' : 'replace');
      return hit.place;
    },
  };
}

const countOf = (elements: Elements): number => Object.values(elements).flat(0).length;
