import { expect, it, vi } from 'vitest';
import { platform, type FileRef } from '../../platform';
import type { CoreSession } from '../../session';
import { createKeptFiles, inOrder } from './keptFiles';

const named = (...names: string[]) =>
  names.map((name) => ({ file: { id: name, name: `${name}.polyfinch`, path: '' }, name }));

it('sorts the shapes as people expect it in their language', () => {
  const shapes = named('Vida 10', 'ızgara', 'Çark', 'Vida 9', 'Cıvata', 'İğne', 'Dişli');
  expect(inOrder(shapes, 'tr').map(({ name }) => name)).toEqual([
    ...['Cıvata', 'Çark', 'Dişli', 'ızgara', 'İğne', 'Vida 9', 'Vida 10'],
  ]);
  expect(shapes[0]?.name).toBe('Vida 10');
});

it('shows a shape once that gets another name while the folder is read', async () => {
  const file = (name: string): FileRef => ({ id: name, name: `${name}.polyfinch`, path: '' });
  const [cup, wheel] = [file('Bardak'), file('Tekerlek')];
  const shape = { file: cup, name: 'Bardak', picture: null };
  const shapes = createKeptFiles('savedShapes');
  shapes.useKept.setState({ all: [shape] });
  let folder = [cup];
  vi.spyOn(platform.savedShapes, 'list').mockImplementation(() => Promise.resolve(folder));
  vi.spyOn(platform.savedShapes, 'rename').mockImplementation(async () => {
    folder = [cup, wheel];
    await new Promise((resolve) => setTimeout(resolve, 5));
    folder = [wheel];
    return wheel;
  });
  const reading = () => shapes.read({} as CoreSession, AbortSignal.timeout(1000));
  await Promise.all([reading(), shapes.rename(shape, 'Tekerlek'), reading()]);
  expect(shapes.useKept.getState().all).toEqual([{ file: wheel, name: 'Tekerlek', picture: null }]);
});
