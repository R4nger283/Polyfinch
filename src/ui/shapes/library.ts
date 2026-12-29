import i18next from 'i18next';
import { PlatformError } from '../../platform';
import type { Settings } from '../state/settings';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import { addFromFile } from './addFromFile';

/** The files are in `parts/`. */
export const readyParts = {
  home: ['chair', 'table', 'sofa', 'bed', 'bookshelf', 'floorLamp', 'plant', 'door', 'window'],
  nature: ['tree', 'pine', 'palm', 'bush', 'rock', 'flower', 'mushroom', 'stump', 'cloud'],
  city: [
    ...(['streetLamp', 'bench', 'crate', 'barrel', 'cone'] as const),
    ...(['trafficLight', 'neonSign', 'airUnit', 'dish'] as const),
  ],
} as const;
export type PartSection = keyof typeof readyParts;
export type PartId = (typeof readyParts)[PartSection][number];

// Why these are addresses and why the options are written out: `exampleModels.ts`.
const files = import.meta.glob<string>('./parts/*.polyfinch', {
  eager: true,
  import: 'default',
  query: '?url&no-inline',
});
const pictures = import.meta.glob<string>('./parts/*.webp', {
  eager: true,
  import: 'default',
});

export const partPicture = (id: PartId): string | undefined => pictures[`./parts/${id}.webp`];

/** The names of its objects are in the language of the user, so there is one file for each. */
export async function loadPart(id: PartId, language: Settings['language']): Promise<Uint8Array> {
  const address = files[`./parts/${id}.${language}.polyfinch`];
  const answer = address === undefined ? null : await fetch(address).catch(() => null);
  // Not a plain error: that would end the session, together with the user's own model.
  if (!answer?.ok) throw new PlatformError('file.notFound', `the part ${id} is missing`);
  return new Uint8Array(await answer.arrayBuffer());
}

/** It becomes part of the scene like anything else, and can be taken apart. */
export function addPart(context: ToolContext, id: PartId): Promise<void> {
  const { language } = useUi.getState().settings;
  const name = i18next.t(`readyParts.${id}`);
  return addFromFile(context, name, () => loadPart(id, language));
}
