import { describe, expect, it } from 'vitest';
import { foldText, search } from './search';

const entry = (...texts: string[]) => ({ texts });
const rotate = entry('Döndür', 'Rotate', 'Seçili nesneyi çevirir.');
const resize = entry('Boyutlandır', 'Scale', 'Seçili nesneyi büyütür.');
const wire = entry('Tel Kafes', 'Wireframe', 'Yalnızca kenar çizgileri görünür.');
const all = [rotate, resize, wire];

describe('foldText', () => {
  it('treats the four Turkish letters i as one and forgets accents', () => {
    expect(foldText('IŞIK İĞNE ışık')).toBe('isik igne isik');
  });
});

describe('search', () => {
  it('finds by the name, by the Blender name and by the description', () => {
    expect(search(all, 'dondur')).toEqual([rotate]);
    expect(search(all, 'scale')).toEqual([resize]);
    expect(search(all, 'KENAR çizgi')).toEqual([wire]);
  });

  it('puts names before descriptions and the start before the middle', () => {
    const say = entry('Sayı', '', 'tel');
    const hotel = entry('Otel');
    expect(search([say, hotel, wire], 'tel')).toEqual([wire, hotel, say]);
  });

  it('puts a whole name before longer ones that begin with it', () => {
    const cut = entry('Halka Kesim', 'Loop Cut');
    const ring = entry('Halka', 'Torus');
    expect(search([cut, ring], 'halka')).toEqual([ring, cut]);
  });

  it('keeps everything without a query and nothing without a match', () => {
    expect(search(all, '  ')).toEqual(all);
    expect(search(all, 'dön yok')).toEqual([]);
  });
});
