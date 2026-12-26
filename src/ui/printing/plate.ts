import { lengthIn, pickLengthUnit } from '../i18n/numbers';
import type { Settings } from '../state/settings';

type PlateSettings = Pick<Settings, 'printPlate' | 'lengthUnit' | 'language'>;

/** What the user's printer has room for, such as `22 × 22 × 25 cm`. */
export function plateText({ printPlate, lengthUnit, language }: PlateSettings): string {
  const unit = pickLengthUnit(Math.max(...printPlate), lengthUnit);
  const quantity = lengthIn(unit, language);
  return `${printPlate.map((side) => quantity.format(side)).join(' × ')} ${unit}`;
}
