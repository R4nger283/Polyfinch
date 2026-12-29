import { type ComponentProps, useLayoutEffect, useRef } from 'react';
import { isWebKit } from '../../platform';
import type { ScreenPoint } from '../../viewport';

/**
 * The picture above the 3D view that lines are drawn into. When a line jumps, WebKitGTK (Linux)
 * paints only a part of it again and leaves the rest as it was, until something else changes there.
 * It paints everything when the picture itself gets another colour, also one that nothing in it uses.
 */
export function Lines(props: ComponentProps<'svg'>) {
  const picture = useRef<SVGSVGElement>(null);
  const count = useRef(0);
  useLayoutEffect(() => {
    if (!picture.current || !isWebKit()) return;
    // Not just one of two: after two changes in one frame it would be the same as before.
    count.current = (count.current + 1) % 256;
    picture.current.style.color = `rgb(0 0 ${String(count.current)})`;
  });
  return <svg aria-hidden {...props} ref={picture} />;
}

/** Drawn twice: with a rim it stands out from every surface. */
export function Rimmed({ path, kind }: { path: string; kind: string }) {
  if (path === '') return null;
  return (
    <>
      <path d={path} className="rim" />
      <path d={path} className={kind} />
    </>
  );
}

/** Where the next click goes; a large ring where it finishes the line. */
export function Target({
  at,
  snaps,
  closes,
}: {
  at: ScreenPoint;
  snaps: boolean;
  closes: boolean;
}) {
  const radius = closes ? 9 : snaps ? 6 : 3.5;
  return (
    <>
      <circle cx={at.x} cy={at.y} r={radius} className="rim" />
      <circle cx={at.x} cy={at.y} r={radius} />
    </>
  );
}

export function Places({ places }: { places: readonly ScreenPoint[] }) {
  return places.map(({ x, y }, index) => (
    <circle key={index} cx={x} cy={y} r={4} className="place" />
  ));
}
