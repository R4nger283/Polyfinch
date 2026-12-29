/**
 * The ready materials that a beginner picks from. All of them are the same few numbers that one
 * can also set by hand. Their names are `material.<key>`.
 */

import type { LookChange } from '../../session';

export interface ReadyMaterial {
  key: string;
  /** Without a colour everything keeps its own: plastic and coloured glass come in all of them. */
  look: LookChange;
}

/** What a picture shows of a material that has no colour of its own. */
export const SAMPLE_COLOR = '#4f8fd9';

/** In rows of four: painted, metal, glass and the like, and what is found outside. */
export const readyMaterials = [
  { key: 'plastic', look: { roughness: 0.35 } },
  { key: 'glossy', look: { roughness: 0.06 } },
  { key: 'matte', look: { roughness: 0.95 } },
  { key: 'glowing', look: { roughness: 0.6, glow: 1.2 } },

  { key: 'gold', look: { color: '#ffcb57', metallic: 1, roughness: 0.2 } },
  { key: 'steel', look: { color: '#c4c9cf', metallic: 1, roughness: 0.36 } },
  { key: 'copper', look: { color: '#eb9a72', metallic: 1, roughness: 0.27 } },
  { key: 'chrome', look: { color: '#eef1f3', metallic: 1, roughness: 0.03 } },

  { key: 'glass', look: { color: '#f4fbff', roughness: 0.02, transparency: 0.95 } },
  { key: 'colouredGlass', look: { roughness: 0.04, transparency: 0.8 } },
  { key: 'frostedGlass', look: { color: '#eef6fa', roughness: 0.55, transparency: 0.6 } },
  { key: 'porcelain', look: { color: '#f5f3ee', roughness: 0.1 } },

  { key: 'wood', look: { color: '#a8713e', roughness: 0.6 } },
  { key: 'stone', look: { color: '#99968e', roughness: 0.95 } },
  { key: 'clay', look: { color: '#c26b4a', roughness: 0.9 } },
  { key: 'rubber', look: { color: '#2b2c30', roughness: 0.75 } },
] as const satisfies readonly ReadyMaterial[];

export type ReadyMaterialKey = (typeof readyMaterials)[number]['key'];

/**
 * What becomes of a surface that gets it. The numbers that a material does not mention are those
 * of new paint, so nothing is left over from the one before: gold that becomes wood is no metal,
 * and bricks that become gold are no bricks. What keeps its colour also keeps its picture: a photo
 * under gloss is still a photo.
 */
export const changeOf = ({ look }: ReadyMaterial): LookChange => ({
  ...{ metallic: 0, roughness: 0.5, transparency: 0, glow: 0 },
  ...(look.color !== undefined && { texture: 'remove' }),
  ...look,
});
