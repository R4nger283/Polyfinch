import { useTranslation } from 'react-i18next';
import { ValueField } from '../components/ValueField';
import { pixels } from '../i18n/numbers';
import { fittingBrush } from '../state/settings';
import { useUi } from '../state/store';

/**
 * How wide the brush is that selects or paints; only while it is in the hand. Belongs into a chip
 * of its own: a wider one could wrap into the next row, away from the pointer that has just chosen
 * the brush.
 */
export function BrushSize() {
  const { t } = useTranslation();
  const { brushSize, language } = useUi((state) => state.settings);
  return (
    <div className="w-36">
      <ValueField
        steppers
        label={t('field.brushSize')}
        value={brushSize}
        quantity={pixels(language)}
        onChange={(size) => {
          useUi.getState().changeSettings({ brushSize: fittingBrush(size) });
        }}
        tutorialId="brush.size"
      />
    </div>
  );
}
