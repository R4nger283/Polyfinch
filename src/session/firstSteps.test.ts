import { readFileSync } from 'node:fs';
import { beforeAll, expect, it, vi } from 'vitest';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { takeFirstSteps } from './firstSteps';
import { createSession } from './index';

const wasmFile = new URL('../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);

beforeAll(() => {
  initSync({ module: readFileSync(wasmFile) });
});

it('really does what comes first: a question that finds nothing would warm up nothing', async () => {
  const session = await createSession();
  const [cube] = session.objects();
  const inBox = vi.spyOn(session, 'boxQuery');
  const inArea = vi.spyOn(session, 'objectsInArea');
  const below = vi.spyOn(session, 'rayQuery');
  const moved = vi.spyOn(session, 'commit');
  takeFirstSteps(session);

  expect(inBox).toHaveReturnedWith([cube?.id]);
  expect(inArea).toHaveReturnedWith([cube?.id]);
  expect(below).toHaveReturnedWith(expect.objectContaining({ object: cube?.id }));
  expect(moved).toHaveBeenCalledOnce();
  expect(session.steps().undone).toHaveLength(1);
});
