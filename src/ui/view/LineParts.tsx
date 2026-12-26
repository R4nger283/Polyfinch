import type { ScreenPoint } from '../../viewport';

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
