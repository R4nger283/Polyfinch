/**
 * Point pairs of the lines around every face, for the wireframe. The triangles inside a face are
 * our own doing and stay invisible.
 *
 * Relies on how the core lays out its buffers: the corners of a face follow each other, so the
 * outline of a face runs from its first vertex to its last and back.
 */
export function edgeIndices(indices: Uint32Array, triangleFaces: Uint32Array): Uint32Array {
  const pairs = new Uint32Array(countCorners(indices) * 2);
  let used = 0;
  let first = 0;
  for (let triangle = 0; triangle < triangleFaces.length;) {
    const face = triangleFaces[triangle];
    let last = first;
    for (; triangle < triangleFaces.length && triangleFaces[triangle] === face; triangle += 1) {
      for (let corner = 0; corner < 3; corner += 1) {
        last = Math.max(last, indices[triangle * 3 + corner] ?? 0);
      }
    }
    for (let vertex = first; vertex <= last; vertex += 1) {
      pairs[used] = vertex;
      pairs[used + 1] = vertex === last ? first : vertex + 1;
      used += 2;
    }
    first = last + 1;
  }
  return pairs.slice(0, used);
}

function countCorners(indices: Uint32Array): number {
  let highest = -1;
  // Not `Math.max(...indices)`: a million arguments overflow the stack.
  for (const index of indices) highest = Math.max(highest, index);
  return highest + 1;
}
