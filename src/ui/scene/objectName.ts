import type { TFunction } from 'i18next';
import type { ObjectName } from '../../session';
import { translateDynamic } from '../i18n';

/** The user's own name, or the default one in the current language; equal names get a number. */
export function objectName(t: TFunction, { key, custom, number }: ObjectName): string {
  const name = custom ?? translateDynamic(t, key, 'object.unnamed');
  return number > 1 ? `${name} ${number}` : name;
}
