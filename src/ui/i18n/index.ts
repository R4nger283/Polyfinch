import i18next, { type ParseKeys, type TFunction } from 'i18next';
import { initReactI18next } from 'react-i18next';
import type { FileErrorCode } from '../../platform';
import type { CoreError } from '../../session';
import { languages, type Language } from './language';
import en from './locales/en.json';
import tr from './locales/tr.json';
import { useUi } from '../state/store';
import { formatLength, pickLengthUnit } from './numbers';

export type TextKey = ParseKeys;

export async function initI18n(language: Language): Promise<void> {
  await i18next.use(initReactI18next).init({
    lng: language,
    fallbackLng: 'en',
    resources: { tr: { translation: tr }, en: { translation: en } },
    // React already escapes; escaping twice would show &#39; instead of an apostrophe.
    interpolation: { escapeValue: false },
  });
  // `{{min, length}}` in a text shows metres from the core as "2,5 cm".
  i18next.services.formatter?.add('length', (metres: number, active) => {
    const unit = pickLengthUnit(metres, useUi.getState().settings.lengthUnit);
    return formatLength(metres, languages.find((code) => code === active) ?? 'en', unit);
  });
}

/** For keys that arrive at run time (from the core or a tool) and so cannot be type-checked. */
export function translateDynamic(
  t: TFunction,
  key: string,
  fallback: TextKey,
  values: Record<string, string | number> = {},
): string {
  return i18next.exists(key) ? t(key as TextKey, values) : t(fallback, values);
}

/** What went wrong and what to do, for errors the core reports instead of doing the work. */
export function coreErrorText(t: TFunction, error: CoreError): string {
  // The key is only known at run time; every key in the core must have a text.
  return t(error.messageKey as 'error.mesh.invalid', error.params);
}

type DiskProblem = FileErrorCode extends `file.${infer Name}` ? Name : never;

/** The same for a file that could not be read or written. */
export function fileErrorText(t: TFunction, code: FileErrorCode): string {
  return t(`error.disk.${code.slice('file.'.length) as DiskProblem}`);
}
