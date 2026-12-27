import type { Shape } from '../../session';
import { newShapeScale, type Viewport } from '../../viewport';
import { useUi } from '../state/store';
import type { ToolContext } from './registry';

/** Numbers of a shape that are not lengths. */
export const countedFields: ReadonlySet<string> = new Set([
  ...['segments', 'rings', 'tubeSegments', 'subdivisions', 'points', 'teeth'],
]);

/** The window with more shapes lies over the place where the new one comes. */
export function closeShapes(): void {
  const { popover, openPopover } = useUi.getState();
  if (popover === 'shapes') openPopover(null);
}

/** Where the user is looking, or beside whatever already stands there. */
export function addNew({ session, viewport }: ToolContext, shape: Shape): void {
  closeShapes();
  const [x, y] = viewport.getCamera().target;
  const position = session.placeFor(shape, [x, y]);
  session.execute({ name: 'object.add', params: { shape, position } });
  viewport.bringIntoView();
}

/** The same shape with all lengths times `scale`. */
export function resized(shape: Shape, scale: number): Shape {
  const entries = Object.entries(shape).map(([key, value]) => [
    key,
    // As many digits as the core keeps.
    typeof value === 'number' && !countedFields.has(key)
      ? Number((value * scale).toPrecision(6))
      : value,
  ]);
  return Object.fromEntries(entries) as Shape;
}

/** How large something new is, 1 being as usual: beside a ring of 2 cm a cube of 1 m is no help. */
export function scaleForNew(viewport: Pick<Viewport, 'getCamera'>): number {
  const { shapeScale: last, fixedShapeScale } = useUi.getState();
  if (fixedShapeScale !== null) return fixedShapeScale;
  const shapeScale = newShapeScale(viewport.getCamera(), last);
  if (shapeScale !== last) useUi.setState({ shapeScale });
  return shapeScale;
}
