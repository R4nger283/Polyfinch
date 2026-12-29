import { useEffect, useState } from 'react';
import type { Measurement, Viewport } from '../../viewport';
import { formatLength, pickLengthUnit } from '../i18n/numbers';
import { useUi } from '../state/store';
import { Lines } from './LineParts';

const letters = ['X', 'Y', 'Z'] as const;

/** The line of the measuring tool with its real length; advanced mode adds the three directions. */
export function MeasureLine({ viewport }: { viewport: Viewport }) {
  const [measurement, setMeasurement] = useState<Measurement | null>(null);
  const { language, lengthUnit, level } = useUi((state) => state.settings);
  useEffect(() => viewport.subscribeMeasurement(setMeasurement), [viewport]);
  if (!measurement) return null;
  const { from, to, offset } = measurement;
  const length = Math.hypot(...offset);
  const unit = pickLengthUnit(length, lengthUnit);
  const middle = { left: (from.x + to.x) / 2, top: (from.y + to.y) / 2 };
  return (
    <>
      <Lines className="measure-line">
        <line x1={from.x} y1={from.y} x2={to.x} y2={to.y} />
        <circle cx={from.x} cy={from.y} r={4} />
        <circle cx={to.x} cy={to.y} r={4} />
      </Lines>
      <output data-tutorial-id="viewport.distance" className="drag-label" style={middle}>
        <b>{formatLength(length, language, unit)}</b>
        {level === 'advanced' &&
          offset.map((side, axis) => (
            <span key={letters[axis]}>
              {letters[axis]} {formatLength(Math.abs(side), language, unit)}
            </span>
          ))}
      </output>
    </>
  );
}
