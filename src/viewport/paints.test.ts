import { Group, ShaderMaterial } from 'three';
import { describe, expect, it } from 'vitest';

import type { MaterialInfo } from '../session';
import { createPaints, drawFrom, PLAIN } from './paints';

const material = (id: number, color: string): MaterialInfo => ({
  id,
  name: { key: 'material.color', custom: null, number: 1 },
  look: { color, metallic: 0, roughness: 0.5, glow: 0, transparency: 0 },
  objects: 1,
});

function setUp() {
  const paints = createPaints();
  const at = (place: number) => {
    const { data } = paints.table.value.image as { data: Uint8Array };
    return [...data.subarray(16 * place, 16 * place + 4)];
  };
  const all = () => [...(paints.table.value.image as { data: Uint8Array }).data];
  return { paints, at, all };
}

describe('createPaints', () => {
  it('keeps the colours of a palette next to each other, and none twice', () => {
    const { paints, at } = setUp();
    paints.set([material(1, '#ff8000'), material(2, '#0000ff')], [[1, null, 2], [], [2], [2]]);
    const first = paints.placeOf([1, null, 2]);
    expect([0, 1, 2].map((slot) => at(first + slot))).toEqual([
      [255, 128, 0, 255],
      [0, 0, 0, 0],
      [0, 0, 255, 255],
    ]);
    expect(at(paints.placeOf([2]))).toEqual([0, 0, 255, 255]);
    expect(paints.placeOf([2])).toBe(3);
    expect(paints.placeOf([])).toBe(PLAIN);
    // Nobody has said that there is one like this.
    expect(paints.placeOf([1])).toBe(PLAIN);
  });

  it('sends the table only when a colour is another one', () => {
    const { paints, at } = setUp();
    const { value: table } = paints.table;
    paints.set([material(1, '#102030')], [[1]]);
    const { version } = table;
    paints.set([material(1, '#102030')], [[1]]);
    expect(table.version).toBe(version);
    paints.set([material(1, '#102031')], [[1]]);
    expect(table.version).toBe(version + 1);
    expect(at(0)).toEqual([16, 32, 49, 255]);
    paints.set([], [[]]);
    expect(paints.placeOf([1])).toBe(PLAIN);
  });

  it('says how metallic, rough and transparent it is, and how it glows', () => {
    const { paints, all } = setUp();
    const gold = material(1, '#ffcc00');
    Object.assign(gold.look, { metallic: 1, roughness: 0.2, transparency: 0.4, glow: 100 });
    paints.set([gold], [[1]]);
    expect(all().slice(4, 12)).toEqual([255, 51, 102, 0, 255, 204, 0, 255]);
    Object.assign(gold.look, { glow: 1, glowColor: '#0000ff' });
    paints.set([gold], [[1]]);
    // The root of a hundredth: also a faint light has steps enough.
    expect(all().slice(8, 12)).toEqual([0, 0, 255, 26]);
  });

  it('grows when there are more colours than places', () => {
    const { paints, at } = setUp();
    const { value: small } = paints.table;
    const materials = Array.from({ length: 700 }, (_, id) => material(id + 1, '#00ff00'));
    paints.set(
      materials,
      materials.map(({ id }) => [id]),
    );
    expect(paints.table.value).not.toBe(small);
    // Four texels each.
    expect(paints.table.value.image.height).toBe(16);
    expect(at(paints.placeOf([700]))).toEqual([0, 255, 0, 255]);
  });
});

it('tells a shared material before each object where its colours begin', () => {
  const shared = new ShaderMaterial({ uniforms: { firstPaint: { value: PLAIN } } });
  const [owner, part, plain] = [new Group(), new Group(), new Group()];
  owner.userData.paint = 7;
  drawFrom(part, owner);
  drawFrom(plain);
  const draw = (it: Group) => {
    shared.uniformsNeedUpdate = false;
    // The rest of what Three.js gives is not looked at.
    const rest = null as never;
    it.onBeforeRender(rest, rest, rest, rest, shared, rest);
    return [shared.uniforms.firstPaint?.value as unknown, shared.uniformsNeedUpdate];
  };
  expect(draw(part)).toEqual([7, true]);
  expect(draw(part)).toEqual([7, false]);
  expect(draw(plain)).toEqual([PLAIN, true]);
});
