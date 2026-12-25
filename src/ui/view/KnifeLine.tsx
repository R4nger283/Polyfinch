import { useEffect } from 'react';
import type { ScreenPoint, Viewport } from '../../viewport';
import { useUi } from '../state/store';
import { useKnife } from './useKnife';

/** Where the knife will cut, and where the next click would lead it. */
export function KnifeLine({ viewport }: { viewport: Viewport }) {
  const knife = useKnife(viewport);
  const count = knife?.places.length;
  useEffect(() => {
    // Why the last click was refused is of no interest once another one has worked.
    if (count !== undefined) useUi.getState().clearNotice();
  }, [count]);
  if (!knife) return null;
  const { places, line, next } = knife;
  return (
    <svg aria-hidden data-tutorial-id="viewport.knife" className="knife-line">
      <Stroke line={line} kind="cut" />
      {next && <Stroke line={next.line} kind={next.problem ? 'refused' : 'next'} />}
      {places.map(({ x, y }, index) => (
        <circle key={index} cx={x} cy={y} r={4} className="place" />
      ))}
      {next && <Target {...next} />}
    </svg>
  );
}

/** Drawn twice: with a rim it stands out from every surface. */
function Stroke({ line, kind }: { line: (readonly [ScreenPoint, ScreenPoint])[]; kind: string }) {
  if (line.length === 0) return null;
  const path = line.flatMap(([from, to]) => ['M', from.x, from.y, 'L', to.x, to.y]).join(' ');
  return (
    <>
      <path d={path} className="rim" />
      <path d={path} className={kind} />
    </>
  );
}

/** A cross where there is no way to; a large ring where the click closes the path. */
function Target({
  at,
  snaps,
  closes,
  problem,
}: NonNullable<ReturnType<typeof useKnife>>['next'] & object) {
  if (problem) {
    const cross = ['M', at.x - 5, at.y - 5, 'l 10 10 m 0 -10 l -10 10'].join(' ');
    return (
      <>
        <path d={cross} className="rim" />
        <path d={cross} className="refused" />
      </>
    );
  }
  const radius = closes ? 9 : snaps ? 6 : 3.5;
  return (
    <>
      <circle cx={at.x} cy={at.y} r={radius} className="rim" />
      <circle cx={at.x} cy={at.y} r={radius} />
    </>
  );
}
