import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it } from 'vitest';
import { fileFormats, initSync } from '../../../crates/core-wasm/pkg/polyfinch_core.js';
import type { FormatInfo } from '../../session/generated/FormatInfo';
import { exportKinds } from '../state/settings';
import { firstKind, kindsFor, partsOf, targets } from './targets';

const core = new URL('../../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);

beforeAll(() => {
  initSync({ module: readFileSync(core) });
});

describe('what a file is for', () => {
  it('leads to every format that the core can write, and to no other one', () => {
    const formats = JSON.parse(fileFormats()) as FormatInfo[];
    const written = formats.filter(({ canExport }) => canExport).map(({ id }) => id);
    const offered = new Set<string>(exportKinds.map((kind) => partsOf(kind)[1]));
    expect([...offered].sort()).toEqual(written.sort());
  });

  it('has two kinds of file at most for a beginner, the best one first', () => {
    expect(targets).toEqual(['print', 'game', 'program']);
    const basic = targets.map((target) => kindsFor(target, 'basic'));
    expect(basic).toEqual([
      ['print.3mf', 'print.stl'],
      ['game.gltf', 'game.obj'],
      ['program.gltf', 'program.obj'],
    ]);
    const advanced = targets.flatMap((target) => kindsFor(target, 'advanced'));
    expect(advanced).toEqual(exportKinds);
  });

  it('is what it was the last time, unless something is about to be printed', () => {
    expect(firstKind('game.obj', 'basic', false)).toBe('game.obj');
    expect(firstKind('game.obj', 'basic', true)).toBe('print.3mf');
    expect(firstKind('print.stl', 'basic', true)).toBe('print.stl');
    // Chosen in Advanced mode, which has been left since.
    expect(firstKind('program.ply', 'advanced', false)).toBe('program.ply');
    expect(firstKind('program.ply', 'basic', false)).toBe('program.gltf');
  });
});
