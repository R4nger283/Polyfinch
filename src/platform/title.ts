const APP_NAME = 'Polyfinch';

/** The file comes first, because the taskbar cuts the end off; the star is what Windows uses. */
export function formatTitle(document: { name: string; unsaved: boolean } | null): string {
  if (!document) return APP_NAME;
  return `${document.unsaved ? '*' : ''}${document.name} - ${APP_NAME}`;
}
