import { readFileSync } from 'node:fs';
import { crc32 } from 'node:zlib';
import { beforeAll, expect, it } from 'vitest';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type Command, type NewImage, type SessionEvent } from '.';

const wasmFile = new URL('../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);

beforeAll(() => {
  initSync({ module: readFileSync(wasmFile) });
});

/** The start of a PNG of 300 x 200 pixels; the core reads no further. */
const HEADER = [0x49, 0x48, 0x44, 0x52, 0, 0, 1, 44, 0, 0, 0, 200, 8, 6, 0, 0, 0];
const checksum = new DataView(new ArrayBuffer(4));
checksum.setUint32(0, crc32(Uint8Array.from(HEADER)));
const FILE = Uint8Array.of(
  ...[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, ...HEADER],
  ...new Uint8Array(checksum.buffer),
);
const PLAN: NewImage = { text: 'Plan', position: [0, 1, 1], width: 3, facing: 'right' };

it('tells how large a picture is without touching the document', async () => {
  const session = await createSession();
  const before = [session.objects(), session.history(), session.isModified()];
  expect(session.imageSize(FILE)).toEqual([300, 200]);
  expect([session.objects(), session.history(), session.isModified()]).toEqual(before);
  expect(session.images()).toEqual([]);
  expect(() => session.imageSize(Uint8Array.of(1, 2, 3))).toThrow('image.notAnImage');
});

it('says how large a file may be before anybody reads it', async () => {
  const session = await createSession();
  const limit = session.largestImage();
  expect(limit).toBe(20 * 1024 * 1024);
  session.checkImageBytes(limit);
  expect(() => {
    session.checkImageBytes(limit + 1);
  }).toThrow('image.tooLarge');
});

it('adds a picture as one step and hands its file back unchanged', async () => {
  const session = await createSession();
  const events: SessionEvent[] = [];
  session.subscribe((event) => events.push(event));
  session.addImage(FILE, PLAN);
  const added = session.objects().find(({ image }) => image);
  expect(added).toMatchObject({ selected: true, name: { custom: 'Plan' }, pointCount: 0 });
  const [info] = session.images();
  expect(info?.id).toBe(added?.image?.image);
  expect([...session.imageBytes(info?.id ?? -1)]).toEqual([...FILE]);
  expect(events).toHaveLength(1);
  expect(events[0]?.changedImages).toEqual([info?.id]);
  session.undo();
  expect(session.images()).toEqual([]);
});

it('keeps the proportions of the picture, whatever is typed or dragged', async () => {
  const session = await createSession();
  session.addImage(FILE, PLAN);
  const card = () => session.objects().find(({ image }) => image)!;
  const { id } = card();
  const size = () => card().size.map((side) => Math.round(side * 1000) / 1000);
  expect(size()).toEqual([3, 0, 2]);
  session.execute({ name: 'object.setSize', params: { object: id, size: [6, 0, 2] } });
  expect(size()).toEqual([6, 0, 4]);
  session.execute({ name: 'object.setSize', params: { object: id, size: [6, 0, 1] } });
  expect(size()).toEqual([1.5, 0, 1]);
  const resize = { objects: [id], pivot: [0, 0, 0] as [number, number, number] };
  session.execute({ name: 'object.resize', params: { ...resize, factor: [1, 1, 2] } });
  expect(size()).toEqual([3, 0, 2]);
});

it('leaves a locked picture out when its group is clicked', async () => {
  const session = await createSession();
  const [cube] = session.objects();
  session.addImage(FILE, PLAN);
  const card = session.objects().find(({ image }) => image)!;
  const objects = [cube!.id, card.id];
  session.execute({ name: 'group.create', params: { objects, text: '' } });
  expect(session.withGroups([cube!.id])).toEqual(objects);
  session.execute({ name: 'image.setLook', params: { objects: [card.id], locked: true } });
  expect(session.withGroups([cube!.id])).toEqual([cube!.id]);
});

it('tells of the last change of the look only what was changed', async () => {
  const session = await createSession();
  session.addImage(FILE, PLAN);
  const { id } = session.objects().find(({ image }) => image)!;
  const command: Command = { name: 'image.setLook', params: { objects: [id], locked: true } };
  session.execute(command);
  // Otherwise "Adjust last action" would offer an opacity that nobody has set.
  expect(session.history().adjustable).toEqual(command);
});
