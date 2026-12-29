import type { Command, CoreSession, Ray, Sight } from './types';

/**
 * What people do first, asked of the core just as the window asks: selecting and moving. Only for
 * `warmUp.ts`: it takes a new document and leaves something else behind.
 *
 * No more than that: what comes later needs little that is new, and the browser would translate
 * what has worked a lot once more, to be faster, which takes 250 MB for a moment.
 */
export function takeFirstSteps(session: CoreSession): void {
  const look = () => {
    session.objects().forEach(({ meshId }) => {
      const nothing = () => undefined;
      const view = { isKnown: false, withLines: false, withUvs: false };
      session.withMeshDrawing(meshId, view, nothing);
      while (session.withMoreOfMesh({ room: nothing, part: nothing }));
    });
    session.groups();
    session.images();
    session.materials();
    session.history();
    session.steps();
    session.counts();
    if (session.isModified()) session.takeJournal();
    session.needsCopy();
  };
  const run = (command: Command) => {
    session.execute(command);
    look();
  };
  look();
  const objects = session.withGroups(session.boxQuery(corners));
  session.withGroups(session.objectsInArea({ corners, size: [100, 100], sight }, brush));
  run({ name: 'selection.set', params: { objects } });
  session.takeJournal();
  run({ name: 'selection.set', params: { objects: [] } });
  const hit = session.rayQuery(middle);
  if (!hit) return;

  session.faceCorners(hit.object, hit.face);
  run({ name: 'selection.set', params: { objects: [hit.object] } });
  session.preview({ name: 'object.move', params: { objects: [hit.object], offset: [0.1, 0, 0] } });
  look();
  session.commit();
  look();
  session.undo();
  look();
}

/** From the front, a little above the cube, which stands around the origin. */
const eye: [number, number, number] = [0, -6, 0.6];
const towards = (x: number, z: number): Ray => ({ origin: eye, direction: [x, 1, z] });
const middle = towards(0, -0.05);
const corners: [Ray, Ray, Ray, Ray] = [
  towards(-0.4, 0.4),
  towards(0.4, 0.4),
  towards(0.4, -0.4),
  towards(-0.4, -0.4),
];
const sight: Sight = { eye, direction: [0, 1, 0], through: false };
const brush = { kind: 'brush' as const, path: [[50, 50]] as [number, number][], radius: 10 };
