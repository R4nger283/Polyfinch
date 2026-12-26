import { useEffect, useState } from 'react';
import type { SketchInfo, Viewport } from '../../viewport';

/** The line that is being drawn with the pencil; null while the pencil is not in use. */
export function useSketch(viewport: Viewport | null | undefined): SketchInfo | null {
  const [sketch, setSketch] = useState<SketchInfo | null>(null);
  useEffect(() => viewport?.subscribeSketch(setSketch), [viewport]);
  return sketch;
}
