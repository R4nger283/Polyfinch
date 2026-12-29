import { useEffect, useState } from 'react';
import type { DragInfo, Viewport } from '../../viewport';
import { Lines } from './LineParts';

/** Longer than any window. */
const FAR = 10_000;

/** Where a plane cuts. It has no ends, so the line goes on, dashed, across the whole view. */
export function CutLine({ viewport }: { viewport: Viewport }) {
  const [drag, setDrag] = useState<DragInfo | null>(null);
  useEffect(() => viewport.subscribeDrag(setDrag), [viewport]);
  if (drag?.kind !== 'bisect') return null;
  const { from, x, y } = drag;
  const [across, down] = [x - from.x, y - from.y];
  const scale = FAR / Math.max(Math.hypot(across, down), 1);
  return (
    <Lines data-tutorial-id="viewport.cutLine" className="measure-line">
      <line
        x1={from.x - across * scale}
        y1={from.y - down * scale}
        x2={from.x + across * scale}
        y2={from.y + down * scale}
        strokeDasharray="4 6"
      />
      <line x1={from.x} y1={from.y} x2={x} y2={y} />
      <circle cx={from.x} cy={from.y} r={4} />
      <circle cx={x} cy={y} r={4} />
    </Lines>
  );
}
