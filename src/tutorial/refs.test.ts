import { beforeAll, describe, expect, it } from 'vitest';
import { createSession, type Command, type CoreSession } from '../session';
import { faceOf } from './refs';
import { loadCore } from './testing';
import type { FaceOf } from './types';

beforeAll(loadCore);

/** A new document whose cube of 1 m has gone through these commands. */
async function cubeAfter(...commands: ((id: number) => Command)[]) {
  const session = await createSession();
  const id = cubeOf(session).id;
  commands.forEach((command) => session.execute(command(id)));
  return session;
}
function cubeOf(session: CoreSession) {
  const [cube] = session.objects();
  if (!cube) throw new Error('nothing there');
  return cube;
}
/** Where the face is that a lesson means; it has to be one that can be selected. */
function middleOf(session: CoreSession, face: Omit<FaceOf, 'of'>) {
  const found = faceOf(session, face, cubeOf(session));
  if (found === null) return null;
  session.execute({ name: 'edit.select', params: { elements: { faces: [found] } } });
  return session.editInfo()?.middle?.map((value) => Number(value.toFixed(3)));
}
const editing = (object: number): Command => ({
  name: 'edit.start',
  params: { object, kind: 'faces' },
});

describe('faceOf', () => {
  it('means the face that is being edited, not what the effects make of it', async () => {
    const session = await cubeAfter(
      (id) => ({
        name: 'modifier.add',
        params: { objects: [id], modifier: { kind: 'smoothSurface' } },
      }),
      editing,
    );
    // The round shape is smaller than the cube around it, and has many more faces.
    expect(cubeOf(session).size[2]).toBeLessThan(0.95);
    expect(middleOf(session, { face: 'top' })).toEqual([0, 0, 1]);
    expect(middleOf(session, { face: 'front' })).toEqual([0, -0.5, 0.5]);
    session.execute({ name: 'edit.stop', params: {} });
    expect(faceOf(session, { face: 'top' }, cubeOf(session))).toBeGreaterThan(5);
  });

  it('looks where the lesson says, measured in what is seen', async () => {
    const session = await cubeAfter(
      (id) => ({ name: 'modifier.add', params: { objects: [id], modifier: { kind: 'mirror' } } }),
      editing,
      () => ({ name: 'mesh.cutLoop', params: { edge: [0, 3], cuts: 3 } }),
      () => ({ name: 'edit.selectKind', params: { kind: 'faces' } }),
    );
    expect(middleOf(session, { face: 'right', at: [1, 0.375, 0.5] })).toEqual([0.5, -0.125, 0.5]);
    session.execute({ name: 'mesh.extrude', params: { distance: 2 } });
    // The mirror has made it wider to the left as well, so the body still lies in the middle.
    expect(middleOf(session, { face: 'top', at: [0.5, 0.875, 1] })).toEqual([0, 0.375, 1]);
    expect(middleOf(session, { face: 'top', at: [0.1, 0.875, 1] })).toBeNull();
  });

  it('is nothing where another object is met first', async () => {
    const session = await cubeAfter((id) => ({
      name: 'object.setSize',
      params: { object: id, size: [1, 1, 0.5] },
    }));
    const cube = cubeOf(session);
    expect(faceOf(session, { face: 'top' }, cube)).not.toBeNull();
    session.execute({ name: 'object.setVisible', params: { objects: [cube.id], visible: false } });
    expect(faceOf(session, { face: 'top' }, cube)).toBeNull();
  });
});
