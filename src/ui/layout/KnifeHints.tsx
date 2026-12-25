import { useTranslation } from 'react-i18next';
import type { KnifeInfo } from '../../viewport';
import { KeyText } from '../components/KeyText';
import { coreErrorText } from '../i18n';

/** What can be done next while a cut is being drawn, for the strip at the bottom. */
export function KnifeHints({ knife, className }: { knife: KnifeInfo; className: string }) {
  const { t } = useTranslation();
  const { places, next } = knife;
  if (next?.problem) {
    return (
      <>
        <li className={`${className} text-ink`}>{coreErrorText(t, next.problem)}</li>
        <li className={className}>
          <KeyText text={t('hint.knife.back')} />
        </li>
      </>
    );
  }
  return (
    <>
      {hintsFor(places.length, next?.closes ?? false).map((hint) => (
        <li key={hint} className={className}>
          <KeyText text={t(`hint.knife.${hint}`)} />
        </li>
      ))}
    </>
  );
}

function hintsFor(places: number, closes: boolean) {
  if (closes) return ['closes', 'back', 'held'] as const;
  if (places < 2) return ['next', 'back', 'held'] as const;
  if (places < 3) return ['next', 'cut', 'back', 'held'] as const;
  return ['next', 'cut', 'close', 'back', 'held'] as const;
}
