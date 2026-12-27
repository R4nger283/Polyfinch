import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it } from 'vitest';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { CoreError, createSession, type CoreSession } from './index';

// What a file and the journal hold is tested in Rust; here only the way through the WASM.
const wasmFile = new URL('../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);

beforeAll(() => {
  initSync({ module: readFileSync(wasmFile) });
});

const move = (session: CoreSession, x: number) => {
  const objects = session.objects().map(({ id }) => id);
  session.execute({ name: 'object.move', params: { objects, offset: [x, 0, 0] } });
};
const place = (session: CoreSession) => session.objects()[0]?.transform.position[0];

describe('files', () => {
  it('opens what was saved, and only a confirmed save counts as saved', async () => {
    const session = await createSession();
    expect(session.isModified()).toBe(false);
    move(session, 2);
    expect(session.isModified()).toBe(true);
    const file = session.save();
    expect(session.isModified()).toBe(true);
    session.markSaved();
    expect(session.isModified()).toBe(false);

    move(session, 1);
    const kinds: string[] = [];
    session.subscribe(({ kind }) => kinds.push(kind));
    session.open(file);
    expect([place(session), session.isModified(), kinds]).toEqual([2, false, ['reset']]);
    expect(session.history().undo).toBeNull();
  });

  it('keeps the document when the file is not one of ours', async () => {
    const session = await createSession();
    move(session, 2);
    expect(() => session.open(new Uint8Array([1, 2, 3]))).toThrow(CoreError);
    expect(place(session)).toBe(2);
  });

  it('takes the materials of an OBJ out of the file next to it', async () => {
    const session = await createSession();
    const [cube] = session.objects();
    const objects = [cube!.id];
    const options = { format: 'obj', fileName: 'my chair' };
    expect(session.exportCompanion(options)).toBeNull();
    const paint = { change: { color: '#d0342c' } };
    session.execute({ name: 'object.setMaterial', params: { objects, paint } });
    const companion = session.exportCompanion(options);
    expect(companion).toMatchObject({ name: 'my_chair.mtl' });
    const file = await session.jobs.convertFile(session.snapshot(), options, 12);
    expect(session.companionsOf(file, 'obj')).toEqual(['my_chair.mtl']);

    const add = async (companions: string[]) =>
      session.addParcel(await session.jobs.readFile(file, { format: 'obj', companions }));
    expect((await add([])).warnings).toMatchObject([{ messageKey: 'warning.import.materials' }]);
    expect((await add([companion!.text])).warnings).toEqual([]);
  });

  it('hands out the picture without opening the file', async () => {
    const session = await createSession();
    const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2]);
    expect(session.thumbnailOf(session.saveCopy(png))).toEqual(png);
    expect(session.thumbnailOf(session.saveCopy())).toBeNull();
    expect(session.isModified()).toBe(false);
  });

  it('brings back what was done after the last save', async () => {
    const before = await createSession();
    move(before, 2);
    const file = before.save();
    let journal = before.takeJournal();
    move(before, 3);
    journal += before.takeJournal();
    expect(before.takeJournal()).toBe('');

    const after = await createSession();
    const { restored, lost } = after.recover(file, `${journal}{"n":3,"do":"exec`);
    expect([place(after), restored, lost]).toEqual([5, 1, 1]);
    expect(after.isModified()).toBe(true);
    after.undo();
    expect(place(after)).toBe(2);
  });

  it('goes on from an automatic copy, which is not a file of the user', async () => {
    const before = await createSession();
    before.takeJournal();
    const copy = before.saveCopy();
    move(before, 2);
    const after = await createSession();
    after.recover(copy, before.takeJournal());
    after.undo();
    expect(after.isModified()).toBe(false);
    after.markUnsaved();
    expect(after.isModified()).toBe(true);
  });

  it('brings back a document that was never saved', async () => {
    const before = await createSession();
    move(before, 4);
    const after = await createSession();
    after.recover(null, before.takeJournal());
    expect(place(after)).toBe(4);
  });
});
