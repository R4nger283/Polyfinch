import { useEffect, useState } from 'react';
import type { SelectionArea as Area, Viewport } from '../../viewport';

/** The line that is being drawn around something, or the round brush where the pointer is. */
export function SelectionArea({ viewport }: { viewport: Viewport }) {
  const [area, setArea] = useState<Area | null>(null);
  useEffect(() => viewport.subscribeSelectionArea(setArea), [viewport]);
  if (!area) return null;
  // Twice: a line in the colour of the panels below makes the other one stand out everywhere.
  const lines = ['below', 'above'] as const;
  if (area.kind === 'outline') {
    const points = area.points.map(({ x, y }) => `${String(x)},${String(y)}`).join(' ');
    return (
      <svg aria-hidden data-tutorial-id="viewport.outline" className="selection-area">
        {lines.map((line) => (
          <polygon key={line} points={points} />
        ))}
      </svg>
    );
  }
  const { center, size, pressed } = area;
  return (
    <svg
      aria-hidden
      data-tutorial-id="viewport.brush"
      data-pressed={pressed}
      className="selection-area"
    >
      {lines.map((line) => (
        <circle key={line} cx={center.x} cy={center.y} r={size / 2} />
      ))}
    </svg>
  );
}
