import i18next from 'i18next';
import { expect, it } from 'vitest';
import { CoreError } from '../../session';
import { coreErrorText, initI18n } from './index';

it('shows lengths in core errors with a unit and in the format of the language', async () => {
  await initI18n('tr');
  const error = new CoreError('shape.sizeOutOfRange', 'error.shape.sizeOutOfRange', {
    min: Math.fround(1e-6),
    max: 1e6,
  });
  expect(coreErrorText(i18next.t, error)).toContain('0,001 mm ile 1000000 m arasında');
  await i18next.changeLanguage('en');
  expect(coreErrorText(i18next.t, error)).toContain('between 0.001 mm and 1000000 m');
});
