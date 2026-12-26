import { useEffect, useState } from 'react';
import type { Level } from '../../ui/state/settings';
import { createFollower, findMarks, findNext, watchLayout, type Mark } from './places';

interface HighlightProps {
  /** Values of `data-tutorial-id`; the same array as long as the step is the same. */
  targets: readonly string[];
  level: Level;
  isEditing: boolean;
}

/** Blue frames around what comes next. They never take a click away from what is below them. */
export function Highlight({ targets, level, isEditing }: HighlightProps) {
  const [marks, setMarks] = useState<readonly Mark[]>([]);
  useEffect(() => {
    // Toolbar and panels may be longer than the window.
    const keepInSight = createFollower();
    function update() {
      const ids = findNext(targets, { level, isEditing });
      keepInSight(ids);
      const next = findMarks(ids);
      // Drawing the same frames again would count as a change of the page, for ever.
      setMarks((old) => (JSON.stringify(old) === JSON.stringify(next) ? old : next));
    }
    const frame = requestAnimationFrame(update);
    const stop = watchLayout(update);
    return () => {
      cancelAnimationFrame(frame);
      stop();
    };
  }, [targets, level, isEditing]);

  return marks.map(({ id, number, inMenu, left, top, width, height }) => (
    <div
      key={id}
      aria-hidden
      data-highlight={id}
      className={`pointer-events-none fixed rounded-lg border-3 border-guide ${inMenu ? 'z-60' : 'z-30'}`}
      style={{ left: left - 3, top: top - 3, width: width + 6, height: height + 6 }}
    >
      {number !== null && (
        <span className="absolute -top-2.5 -left-2.5 grid size-5 place-items-center rounded-full bg-guide text-small font-semibold text-bench">
          {number}
        </span>
      )}
    </div>
  ));
}
