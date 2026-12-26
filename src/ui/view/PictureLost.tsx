import { TriangleAlert } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { Loss } from '../../viewport';

/** Why the 3D view is empty, and what to do about it. */
export function PictureLost({ loss }: { loss: Loss }) {
  const { t } = useTranslation();
  return (
    // Beside the view cube and the buttons below it.
    <div className="pointer-events-none absolute inset-y-0 right-48 left-0 flex items-center justify-center p-4">
      <div
        role="alert"
        data-tutorial-id="viewport.loss"
        className="overlay flex max-w-md items-start gap-3 p-4"
      >
        <TriangleAlert size={24} aria-hidden className="shrink-0 text-accent" />
        <div className="flex flex-col gap-1">
          <p className="text-body font-semibold">{t(`viewport.loss.${loss}.title`)}</p>
          <p className="text-small text-soft">{t(`viewport.loss.${loss}.body`)}</p>
        </div>
      </div>
    </div>
  );
}
