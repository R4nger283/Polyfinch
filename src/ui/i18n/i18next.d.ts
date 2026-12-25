import 'i18next';
import type tr from './locales/tr.json';

// Turkish is the first language of the app, so its file defines which keys exist.
declare module 'i18next' {
  interface CustomTypeOptions {
    defaultNS: 'translation';
    resources: { translation: typeof tr };
  }
}
