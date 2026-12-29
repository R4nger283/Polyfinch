import { describe, expect, it } from 'vitest';
import type { Pattern } from '../../session';
import en from '../i18n/locales/en.json';
import { changeOf, readyMaterials, SAMPLE_COLOR, type ReadyMaterial } from './readyMaterials';
import { patternPicture, readyPatterns } from './readyPatterns';

const materials: readonly ReadyMaterial[] = readyMaterials;
const find = (key: string) => {
  const found = materials.find((material) => material.key === key);
  if (!found) throw new Error(`no ready material ${key}`);
  return found;
};

describe('ready materials', () => {
  it('have different names and different looks', () => {
    expect(new Set(materials.map(({ key }) => key)).size).toBe(materials.length);
    for (const { key } of materials) expect(en.material).toHaveProperty(key);
    expect(new Set(materials.map(({ look }) => JSON.stringify(look))).size).toBe(materials.length);
  });

  it('stay within what a material can be', () => {
    for (const material of materials) {
      const { color, metallic, roughness, transparency, glow } = {
        ...{ color: SAMPLE_COLOR, metallic: -1, roughness: -1, transparency: -1, glow: -1 },
        ...changeOf(material),
      };
      expect(color).toMatch(/^#[0-9a-f]{6}$/);
      for (const share of [metallic, roughness, transparency]) {
        expect(share).toBeGreaterThanOrEqual(0);
        expect(share).toBeLessThanOrEqual(1);
      }
      expect(glow).toBeGreaterThanOrEqual(0);
      expect(glow).toBeLessThanOrEqual(100);
      // Nothing is a metal that one sees through.
      expect(metallic * transparency).toBe(0);
    }
  });

  it('leave the colour and the picture alone where any colour is possible', () => {
    expect(changeOf(find('plastic'))).not.toHaveProperty('color');
    expect(changeOf(find('plastic'))).not.toHaveProperty('texture');
    expect(changeOf(find('gold'))).toHaveProperty('color');
  });

  it('leave nothing over from the material before', () => {
    expect(changeOf(find('wood'))).toEqual({
      ...{ color: '#a8713e', metallic: 0, roughness: 0.6, transparency: 0, glow: 0 },
      texture: 'remove',
    });
  });
});

describe('ready patterns', () => {
  it('are all that the core knows, with a name and a picture', () => {
    // A new one in the core is missing here until it has a button.
    const known: Record<Pattern, true> = {
      ...{ brick: true, planks: true, tiles: true, concrete: true },
      ...{ fabric: true, leather: true, panel: true, neon: true },
    };
    expect([...readyPatterns].sort()).toEqual(Object.keys(known).sort());
    for (const pattern of readyPatterns) {
      expect(en.material).toHaveProperty(pattern);
      expect(patternPicture(pattern)).toBeTruthy();
      expect(materials.some(({ key }) => key === pattern)).toBe(false);
    }
  });
});
