import { expect, it } from 'vitest';
import { inOrder } from './savedShapes';

const named = (...names: string[]) =>
  names.map((name) => ({ file: { id: name, name: `${name}.polyfinch`, path: '' }, name }));

it('sorts the shapes as people expect it in their language', () => {
  const shapes = named('Vida 10', 'ızgara', 'Çark', 'Vida 9', 'Cıvata', 'İğne', 'Dişli');
  expect(inOrder(shapes, 'tr').map(({ name }) => name)).toEqual([
    ...['Cıvata', 'Çark', 'Dişli', 'ızgara', 'İğne', 'Vida 9', 'Vida 10'],
  ]);
  expect(shapes[0]?.name).toBe('Vida 10');
});
