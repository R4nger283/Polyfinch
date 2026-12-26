import { useTranslation } from 'react-i18next';
import type { SketchInfo } from '../../viewport';
import { KeyText } from '../components/KeyText';

/** What can be done next while a shape is being drawn, for the strip at the bottom. */
export function SketchHints({ sketch, className }: { sketch: SketchInfo; className: string }) {
  const { t } = useTranslation();
  return (
    <>
      {hintsFor(sketch).map((hint) => (
        <li key={hint} className={className}>
          <KeyText text={t(`hint.sketch.${hint}`)} />
        </li>
      ))}
    </>
  );
}

function hintsFor({ body, line, byHand, next, typed }: SketchInfo) {
  if (byHand) return [body === 'thick' ? 'around' : 'release', 'cancel'] as const;
  if (typed !== null) return ['place', 'back'] as const;
  if (next?.closes) return ['closes', 'back'] as const;
  const isTurned = body === 'turned';
  if (line.length < (isTurned ? 2 : 3)) return ['next', 'back', 'length'] as const;
  return ['next', 'finish', isTurned ? 'axis' : 'close', 'back', 'length'] as const;
}
