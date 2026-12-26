import { useEffect } from 'react';
import type { ScreenPoint, Viewport } from '../../viewport';
import { useUi } from '../state/store';
import { Places, Rimmed, Target } from './LineParts';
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
    <svg aria-hidden data-tutorial-id="viewport.knife" className="drawn-line">
      <Rimmed path={pieces(line)} kind="cut" />
      {next && <Rimmed path={pieces(next.line)} kind={next.problem ? 'refused' : 'next'} />}
      <Places places={places} />
      {next &&
        (next.problem ? (
          // There is no way to it.
          <Rimmed
            path={['M', next.at.x - 5, next.at.y - 5, 'l 10 10 m 0 -10 l -10 10'].join(' ')}
            kind="refused"
          />
        ) : (
          <Target {...next} />
        ))}
    </svg>
  );
}

const pieces = (line: readonly (readonly [ScreenPoint, ScreenPoint])[]) =>
  line.flatMap(([from, to]) => ['M', from.x, from.y, 'L', to.x, to.y]).join(' ');
