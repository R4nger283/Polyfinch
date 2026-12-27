import { t } from 'i18next';
import { beforeAll, describe, expect, it } from 'vitest';
import type { MaterialInfo, MaterialLook } from '../../session';
import { initI18n } from '../i18n';
import { changed, hasAlready, materialName, otherColors, readyOne } from './materials';
import { changeOf, readyMaterials } from './readyMaterials';

const paint: MaterialLook = {
  ...{ color: '#d2433c', metallic: 0, roughness: 0.5, glow: 0, transparency: 0 },
};
const lamp: MaterialLook = { ...paint, glow: 2, glowColor: '#ffffff' };

describe('changed', () => {
  it('leaves alone what is not mentioned', () => {
    expect(changed(lamp, { roughness: 0.1 })).toEqual({ ...lamp, roughness: 0.1 });
    expect(changed(paint, {})).toEqual(paint);
  });

  it('leaves a light its colour until it goes out', () => {
    expect(changed(lamp, { glow: 1 })).toEqual({ ...lamp, glow: 1 });
    expect(changed(lamp, { glow: 0 })).toEqual({ ...paint, glow: 0 });
    expect(changed(lamp, { glow: 1, glowColor: '#0000ff' }).glowColor).toBe('#0000ff');
  });
});

describe('hasAlready', () => {
  it('compares everything that would change', () => {
    expect(hasAlready(paint, { color: paint.color, roughness: 0.5 })).toBe(true);
    expect(hasAlready(paint, { roughness: 0.4 })).toBe(false);
    expect(hasAlready(lamp, { glow: 2 })).toBe(true);
    expect(hasAlready(lamp, { glow: 0 })).toBe(false);
  });
});

describe('materialName', () => {
  beforeAll(() => initI18n('en'));
  const info = (look: MaterialLook, custom: string | null = null): MaterialInfo => ({
    ...{ id: 1, look, objects: 1 },
    name: { key: 'material.color', custom, number: 1 },
  });
  const ready = (key: string) => {
    const found = readyMaterials.find((it) => it.key === key);
    if (!found) throw new Error(`no ready material ${key}`);
    return changed(paint, changeOf(found));
  };

  it('says in words what a material without a name is', () => {
    expect(materialName(t, info(paint))).toBe('Red');
    expect(materialName(t, info({ ...paint, color: '#123456' }))).toBe('#123456');
    expect(materialName(t, info(ready('gold')))).toBe('Gold');
    expect(materialName(t, info(ready('plastic')))).toBe('Plastic, Red');
    expect(materialName(t, info(ready('gold'), 'Ring'))).toBe('Ring');
  });

  it('lists a colour once, however many materials have it', () => {
    const own = { ...paint, color: '#123456' };
    const all = [paint, own, { ...own, metallic: 1 }, ready('gold')].map((look) => info(look));
    expect(otherColors(all)).toEqual(['#123456', '#ffcb57']);
  });

  it('knows every ready material again, in any colour', () => {
    for (const { key } of readyMaterials) expect(readyOne(ready(key))?.key).toBe(key);
    expect(readyOne(paint)).toBeUndefined();
  });
});
