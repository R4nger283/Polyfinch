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

describe('the picture of a material', () => {
  const texture = {
    ...{ image: 1, turn: 0 },
    ...{ size: [2, 1] as [number, number], shift: [0, 0] as [number, number] },
  };
  const photo: MaterialLook = { ...paint, texture };

  it('stays when something else changes', () => {
    expect(changed(photo, { roughness: 0.1 })).toEqual({ ...photo, roughness: 0.1 });
    expect(hasAlready(photo, { roughness: 0.5 })).toBe(true);
  });

  it('keeps its proportions when it is made larger', () => {
    const larger = changed(photo, { texture: { adjust: { width: 6 } } });
    expect(larger.texture).toEqual({ ...texture, size: [6, 3] });
    const turned = changed(photo, { texture: { adjust: { turn: 1, shift: [3, 4] } } });
    expect(turned.texture).toEqual({ ...texture, turn: 1, shift: [3, 4] });
    expect(changed(paint, { texture: { adjust: { width: 6 } } })).toEqual(paint);
  });

  it('can be another one or gone', () => {
    const other = { ...texture, image: 2 };
    expect(changed(paint, { texture: { put: other } })).toEqual({ ...paint, texture: other });
    expect(changed(photo, { texture: 'remove' })).toEqual(paint);
    expect(hasAlready(photo, { texture: 'remove' })).toBe(false);
  });

  it('can lose one of the further pictures', () => {
    const shiny = { ...paint, texture: { ...texture, maps: { roughness: 2, bumps: 3 } } };
    const change = { texture: { removeMap: 'bumps' } } as const;
    expect(changed(shiny, change).texture?.maps).toEqual({ roughness: 2 });
    expect(hasAlready(shiny, change)).toBe(false);
  });

  it('is as rough and bright as usual without the pictures that said it', () => {
    const lit = { roughness: 1, glow: 1, glowColor: '#ffffff' };
    const lamp = { ...paint, ...lit, texture: { ...texture, maps: { roughness: 2, glow: 3 } } };
    const dark = changed(lamp, { texture: { removeMap: 'glow' } });
    expect(dark).toMatchObject({ roughness: 1, glow: 0 });
    expect(dark.glowColor).toBeUndefined();
    expect(changed(lamp, { texture: 'remove' })).toEqual(paint);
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
    ...{ id: 1, look, objects: 1, pattern: null },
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
    const texture = {
      image: 1,
      size: [1, 1] as [number, number],
      turn: 0,
      shift: [0, 0] as [number, number],
    };
    const wall = { ...info({ ...paint, color: '#ffffff', texture }), pattern: 'brick' as const };
    expect(materialName(t, wall)).toBe('Brick');
    const painted = { ...wall, look: { ...wall.look, color: paint.color } };
    expect(materialName(t, painted)).toBe('Brick, Red');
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
