import { useEffect } from 'react';
import type { ScreenPoint, SketchInfo, Viewport } from '../../viewport';
import { formatLength, pickLengthUnit, typedUnit } from '../i18n/numbers';
import { useUi } from '../state/store';
import { Places, Rimmed, Target } from './LineParts';
import { useSketch } from './useSketch';

/** What has been drawn with the pencil, and where the next click would lead it. */
export function SketchLine({ viewport }: { viewport: Viewport }) {
  const sketch = useSketch(viewport);
  const count = sketch && sketch.corners.length + Number(sketch.byHand);
  useEffect(() => {
    // Why the last click was refused is of no interest once another one has worked.
    if (count) useUi.getState().clearNotice();
  }, [count]);
  if (!sketch) return null;
  const { line, corners, next } = sketch;
  return (
    <>
      <svg aria-hidden data-tutorial-id="viewport.sketch" className="drawn-line">
        <Rimmed path={through(line)} kind="cut" />
        <Rimmed path={through(aheadOf(sketch))} kind="next" />
        <Places places={corners} />
        {next && <Target {...next} />}
      </svg>
      {next && <Length {...{ next }} typed={sketch.typed} />}
    </>
  );
}

/** What there is to hold on to. Below the buttons, because it runs across the whole view. */
export function SketchBack({ viewport }: { viewport: Viewport }) {
  const sketch = useSketch(viewport);
  if (!sketch) return null;
  const { line, next, patch, axis, floor, mirrored } = sketch;
  // What the line goes around: for something turned both halves of what is seen from the side.
  const area = [...line, ...aheadOf(sketch).slice(1), ...mirrored.toReversed()];
  return (
    <svg aria-hidden data-tutorial-id="viewport.sketchBack" className="drawn-line">
      <path d={through(area)} className="area" />
      <path d={through(floor ?? [])} className="floor" />
      <path d={through(axis ?? [])} className="axis" />
      <path d={through(mirrored)} className="mirrored" />
      {next?.guides.map((guide, index) => (
        <path key={index} d={through(guide)} className="guide" />
      ))}
      {patch.length > 0 && <path d={`${through(patch)} Z`} className="patch" />}
    </svg>
  );
}

/** From the last place to where the next click goes. */
function aheadOf({ line, next, byHand }: SketchInfo): ScreenPoint[] {
  const end = line.at(-1);
  return next && end && !byHand ? [end, next.at] : [];
}

const through = (points: readonly ScreenPoint[]) =>
  points.length < 2 ? '' : `M ${points.map(({ x, y }) => `${String(x)} ${String(y)}`).join(' L ')}`;

/** How long the piece will be that the next click adds. */
function Length({
  next: { at, length },
  typed,
}: {
  next: NonNullable<SketchInfo['next']>;
  typed: string | null;
}) {
  const { language, lengthUnit } = useUi((state) => state.settings);
  if (!length && typed === null) return null;
  // A unit that was typed, also half of one, is already there.
  const typedText = typed?.includes(' ') ? typed : `${typed ?? ''} ${typedUnit(lengthUnit)}`;
  const unit = pickLengthUnit(length ?? 0, lengthUnit);
  return (
    <output
      data-tutorial-id="viewport.sketchLength"
      className="drag-label"
      style={{
        left: `min(${String(at.x)}px, 100% - 8rem)`,
        top: `min(${String(at.y)}px, 100% - 4rem)`,
      }}
    >
      {typed === null ? formatLength(length ?? 0, language, unit) : typedText}
    </output>
  );
}
