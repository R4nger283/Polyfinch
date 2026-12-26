/**
 * What the graphics card has is not kept here a second time: a large model would need its memory
 * twice. Only what changes is written again.
 */
import { BufferAttribute, type TypedArray } from 'three';

/**
 * Stand-ins as long as the array that was dropped. Only the places written since then are right,
 * and only those are ever sent; the system gives real memory only to them as well.
 */
const standIns = new WeakSet<TypedArray>();

/** The array is dropped once the graphics card has it. */
export function uploadOnce(copy: TypedArray, itemSize: number): BufferAttribute {
  const attribute = new BufferAttribute(copy, itemSize);
  attribute.onUpload(() => {
    if (!standIns.has(attribute.array)) attribute.array = new Float32Array();
  });
  return attribute;
}

/** After the last `overwrite` for now. False if the graphics card does not have it all yet. */
export function dropStandIn(attribute: BufferAttribute): boolean {
  if (!standIns.has(attribute.array)) return true;
  if (attribute.updateRanges.length > 0) return false;
  attribute.array = new Float32Array();
  return true;
}

/** Overwrites the numbers from `at` on in an attribute of `uploadOnce`. */
export function overwrite(
  attribute: BufferAttribute,
  at: number,
  values: Float32Array | Uint32Array,
): void {
  if (values.length === 0) return;
  if (attribute.array.length === 0) {
    const length = attribute.count * attribute.itemSize;
    const isWhole = values instanceof Uint32Array;
    attribute.array = isWhole ? new Uint32Array(length) : new Float32Array(length);
    standIns.add(attribute.array);
  }
  attribute.array.set(values, at);
  // What has not been sent at all yet goes as a whole.
  if (standIns.has(attribute.array)) attribute.addUpdateRange(at, values.length);
  attribute.needsUpdate = true;
}
