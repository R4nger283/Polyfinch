import { PlatformError } from '../../platform';
import type { Settings } from '../state/settings';

/** The files are in `examples/`. */
export const examples = ['table', 'breakfast', 'house', 'rocket'] as const;
export type ExampleId = (typeof examples)[number];

// Addresses of files, not `data:` ones: the finished program may not fetch those. The options are
// written out, because the bundler reads them without running them and does not follow a spread:
// the development server works all the same, only `vite build` fails.
const files = import.meta.glob<string>('./examples/*.polyfinch', {
  eager: true,
  import: 'default',
  query: '?url&no-inline',
});
const pictures = import.meta.glob<string>('./examples/*.webp', {
  eager: true,
  import: 'default',
});

export const examplePicture = (id: ExampleId, theme: 'dark' | 'light'): string | undefined =>
  pictures[`./examples/${id}.${theme}.webp`];

/** The names of the objects are in the language of the user, so there is one file for each. */
export async function loadExample(
  id: ExampleId,
  language: Settings['language'],
): Promise<Uint8Array> {
  const address = files[`./examples/${id}.${language}.polyfinch`];
  const answer = address === undefined ? null : await fetch(address).catch(() => null);
  // Not a plain error: that would end the session, together with the user's own model.
  if (!answer?.ok) throw new PlatformError('file.notFound', `the example ${id} is missing`);
  return new Uint8Array(await answer.arrayBuffer());
}
