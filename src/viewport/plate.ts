/** The plate of a 3D printer, as it lies on the ground below the model. */
import { centerOf, joined, type Bounds } from './camera';

export interface Plate {
  /** Where its middle is. */
  center: [number, number];
  /** Half of its width and depth. */
  half: [number, number];
}

/**
 * In the middle of the world, so that something can be put in its place on it. A model that stands
 * somewhere else gets it from below: the file for the printer puts it in the middle anyway.
 */
export function plateUnder(sides: readonly [number, number], model: Bounds | null): Plate {
  const half: Plate['half'] = [sides[0] / 2, sides[1] / 2];
  const isOn = ([0, 1] as const).every(
    (axis) => !model || (model.min[axis] < half[axis] && model.max[axis] > -half[axis]),
  );
  const [x, y] = model && !isOn ? centerOf(model) : [0, 0];
  return { center: [x, y], half };
}

/** The model with the plate that lies there, for a view that shows both. */
export function withPlate(model: Bounds | null, plate: Plate | null): Bounds | null {
  if (!plate) return model;
  const {
    center: [x, y],
    half: [width, depth],
  } = plate;
  const ground: Bounds = { min: [x - width, y - depth, 0], max: [x + width, y + depth, 0] };
  return model ? joined(model, ground) : ground;
}
