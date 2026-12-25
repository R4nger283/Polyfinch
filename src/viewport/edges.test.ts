import { describe, expect, it } from 'vitest';
import { edgeIndices } from './edges';

describe('edgeIndices', () => {
  it('runs around every face and leaves out the lines inside', () => {
    // A square of two triangles, then a single triangle.
    const indices = new Uint32Array([0, 1, 2, 0, 2, 3, 4, 5, 6]);
    const faces = new Uint32Array([0, 0, 1]);
    expect([...edgeIndices(indices, faces)]).toEqual([0, 1, 1, 2, 2, 3, 3, 0, 4, 5, 5, 6, 6, 4]);
  });

  it('is empty for a mesh without faces', () => {
    expect(edgeIndices(new Uint32Array(), new Uint32Array())).toHaveLength(0);
  });
});
