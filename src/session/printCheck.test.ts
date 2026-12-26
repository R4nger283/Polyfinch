import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import {
  createSession,
  type Command,
  type CoreSession,
  type PrintFlaw,
  type PrintOptions,
} from './index';
import { carryOut } from './job';
import { parsePrintCheck } from './printCheck';

const wasmFile = new URL('../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);
beforeAll(() => {
  initSync({ module: readFileSync(wasmFile) });
});

const printer: PrintOptions = { plate: [0.2, 0.2, 0.2], thinnest: 0.001 };
const cube = (size: number): Command => ({
  name: 'object.add',
  params: { shape: { kind: 'cube', size }, position: [0, 0, 0] },
});

function empty(session: CoreSession) {
  const objects = session.objects().map(({ id }) => id);
  session.execute({ name: 'object.delete', params: { objects } });
}

/** What a worker answers about a scene with only these, from the real core. */
async function checked(commands: readonly Command[], options = printer) {
  const session = await createSession();
  empty(session);
  commands.forEach((command) => session.execute(command));
  const onProgress = vi.fn<(part: number) => void>();
  const look = () => {
    const file = session.snapshot();
    const job = { name: 'checkPrint', file, options: JSON.stringify(options) } as const;
    return parsePrintCheck(carryOut(job, onProgress));
  };
  return { session, onProgress, look, found: look() };
}
const flawsOf = ({ report }: { report: { findings: { flaw: PrintFlaw }[] } }) =>
  report.findings.map(({ flaw }) => flaw);

describe('what the core says about a print', () => {
  it('is nothing about a small cube, except how large and how thick it is', async () => {
    const { found, onProgress } = await checked([cube(0.05)]);
    expect(found.report.findings).toEqual([]);
    expect(found.report.size.map((side) => side.toFixed(4))).toEqual(Array(3).fill('0.0500'));
    expect(found.report.thinnest).toBeCloseTo(0.05, 4);
    expect([found.lines.length, found.triangles.length]).toEqual([0, 0]);
    expect(onProgress).toHaveBeenCalled();
  });

  it('comes with lines and triangles that belong to its places', async () => {
    const thin: Command = {
      name: 'object.add',
      params: { shape: { kind: 'plane', size: 0.05, segments: 1 }, position: [0, 0, 0.01] },
    };
    const { found } = await checked([thin]);
    expect(flawsOf(found)).toContain('open');
    const places = found.report.findings.flatMap((finding) => finding.places);
    const last = <Key extends 'lines' | 'triangles'>(key: Key) =>
      Math.max(...places.map((place) => place[key][0] + place[key][1]));
    expect(last('lines') * 6).toBe(found.lines.length);
    expect(last('triangles') * 9).toBe(found.triangles.length);
    for (const at of [...found.lines.keys()].filter((index) => index % 3 === 2)) {
      expect(found.lines[at]).toBeCloseTo(0.01, 6);
    }
  });

  it('offers commands that help, one after the other', async () => {
    const { session, found, look } = await checked([cube(1)]);
    expect(flawsOf(found)).toEqual(['tooLarge']);
    const [shrink] = found.report.findings[0]?.repairs ?? [];
    if (!shrink) throw new Error('it can be made smaller');
    session.execute(shrink);
    expect(flawsOf(look())).toEqual([]);
  });

  it('refuses a printer that cannot be, and a scene without anything', async () => {
    await expect(checked([cube(1)], { ...printer, thinnest: -1 })).rejects.toThrow();
    const { session, look } = await checked([cube(1)]);
    empty(session);
    expect(look).toThrow(expect.objectContaining({ code: 'export.empty' }));
  });

  it('is not taken for complete when it has another length than it says', () => {
    expect(() => parsePrintCheck(new Uint8Array(16))).toThrow('16 bytes instead of 12');
  });
});
