import { readFileSync } from 'node:fs';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { initSync } from '../../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type Command, type CoreSession } from '../../session';
import { useUi } from '../state/store';
import { startEditing, stopEditing } from './editTools';
import { fitReach, tools, visibleTools, type ToolContext } from './registry';
import { runTool } from './runTool';
import { usableTool } from './useEditing';

const wasmFile = '../../../crates/core-wasm/pkg/polyfinch_core_bg.wasm';
let session: CoreSession;

beforeAll(() => {
  initSync({ module: readFileSync(new URL(wasmFile, import.meta.url)) });
});
beforeEach(async () => {
  session = await createSession();
  useUi.getState().clearNotice();
});

/** As a click on its button does. */
function use(id: string) {
  const tool = tools.find((it) => it.id === id);
  if (!tool) throw new Error(`no tool ${id}`);
  // None of the tools tried here needs more than the session.
  runTool(tool, { session } as ToolContext);
}
const notice = () => useUi.getState().notice;
const editing = () => session.editInfo()?.kind ?? null;

describe('hiding and showing', () => {
  it('says so when nothing is left to hide or to show', () => {
    const [cube] = session.objects();
    session.execute({ name: 'selection.set', params: { objects: cube ? [cube.id] : [] } });
    for (const id of ['showHidden', 'showOnly']) {
      useUi.getState().clearNotice();
      use(id);
      expect(notice(), id).toMatchObject({ error: { code: 'edit.nothingChanges' } });
    }
    // What is selected of the edited object has nothing to do with it.
    startEditing(session, 'faces');
    useUi.getState().clearNotice();
    use('showHidden');
    expect(notice()).toMatchObject({ error: { code: 'edit.nothingChanges' } });
  });
});

describe('the editing mode', () => {
  it('begins with the only object, also when nothing is selected', () => {
    startEditing(session, 'faces');
    expect(session.editInfo()).toMatchObject({ kind: 'faces', selected: 0, faces: 6 });
    stopEditing(session);
    expect(editing()).toBeNull();
    // Leaving twice is no mistake.
    stopEditing(session);
  });

  it('asks for one object when there are several', () => {
    const shape = { kind: 'cube', size: 1 } as const;
    session.execute({ name: 'object.add', params: { shape, position: [3, 0, 0] } });
    session.execute({ name: 'selection.set', params: { objects: [] } });
    use('editMode');
    expect(editing()).toBeNull();
    expect(notice()).toMatchObject({ kind: 'coreError', error: { code: 'selection.notOne' } });
  });

  it('has no button that does nothing without a word', () => {
    use('selectAll');
    for (const id of ['dropToGround', 'flatLook', 'originToBase', 'showOnly']) {
      useUi.getState().clearNotice();
      use(id);
      expect(notice(), id).toMatchObject({ error: { code: 'edit.nothingChanges' } });
    }
    startEditing(session, 'faces');
    for (const id of ['selectLinked', 'selectMore', 'selectLess']) {
      useUi.getState().clearNotice();
      use(id);
      expect(notice(), id).toMatchObject({ error: { code: 'edit.nothingSelected' } });
    }
    session.execute({ name: 'edit.selectBy', params: { by: 'all' } });
    use('selectMore');
    expect(notice()).toMatchObject({ error: { code: 'edit.nothingChanges' } });
  });

  it('is switched by one key and comes back with what was selected last time', () => {
    use('editEdges');
    expect(editing()).toBe('edges');
    use('editMode');
    expect(editing()).toBeNull();
    use('editMode');
    expect(editing()).toBe('edges');
  });

  it('mirrors what is done, and says why when it cannot', () => {
    startEditing(session, 'faces');
    use('mirrorEditing');
    expect(session.editInfo()?.mirror).toBe(true);
    const mirrorTool = tools.find(({ id }) => id === 'mirrorEditing');
    expect(mirrorTool?.isOn?.(useUi.getState(), session.editInfo())).toBe(true);
    use('mirrorEditing');
    expect(session.editInfo()?.mirror).toBe(false);

    // With its centre beside it, an object has only one side.
    session.execute({ name: 'edit.selectBy', params: { by: 'all' } });
    session.execute({ name: 'mesh.move', params: { offset: [3, 0, 0] } });
    use('mirrorEditing');
    expect(session.editInfo()?.mirror).toBe(false);
    expect(notice()).toMatchObject({ kind: 'coreError', error: { code: 'edit.notSymmetric' } });
  });

  it.each([0, Math.PI, 0.7])(
    'makes both sides like the one where something is selected (turned by %d)',
    (angle) => {
      const [object] = session.objects();
      const turn = { objects: [object?.id ?? 0], axis: [0, 0, 1], pivot: [0, 0, 0], angle };
      if (angle > 0) session.execute({ name: 'object.rotate', params: turn } as Command);
      const width = () => session.objects()[0]?.size[0] ?? 0;
      startEditing(session, 'faces');
      let tried = 0;
      for (let face = 0; face < 6; face += 1) {
        const elements = { faces: [face] };
        session.execute({ name: 'edit.select', params: { elements, how: 'replace' } });
        session.execute({ name: 'mesh.extrude', params: { distance: 0.5 } });
        if (width() > 1.25) {
          use('symmetrize');
          expect(width()).toBeCloseTo(2, 5);
          use('symmetrize');
          expect(notice()).toMatchObject({ error: { code: 'edit.nothingChanges' } });
          session.undo();
          tried += 1;
        }
        session.undo();
      }
      // The walls to the left and to the right.
      expect(tried).toBe(2);
    },
  );

  it.each(['front', 'back'] as const)('makes a half whole again (%s)', (keep) => {
    startEditing(session, 'faces');
    const plane = { place: [0, 0, 0], direction: [1, 0, 0] };
    const cut = { name: 'mesh.bisect', params: { ...plane, keep, close: false } } as Command;
    session.execute(cut);
    const width = () => session.objects()[0]?.size[0];
    // The line of the cut is selected, and that is in the middle.
    expect(width()).toBeCloseTo(0.5, 5);
    use('symmetrize');
    expect(width()).toBeCloseTo(1, 5);
    session.undo();
    session.execute({ name: 'edit.selectBy', params: { by: 'nothing' } });
    use('symmetrize');
    expect(width()).toBeCloseTo(1, 5);
    expect(notice()).toBeNull();
  });

  it('remembers how far a soft selection reaches, unless that makes no sense here', () => {
    const { changeSettings } = useUi.getState();
    const reach = () => useUi.getState().settings.softRadius;
    for (const [size, remembered, expected] of [
      [1, 0.3, 0.3],
      [0.01, 0.5, 0.003],
      [100, 0.5, 30],
      // The smallest one that can be set.
      [0.0005, 0.5, 0.001],
    ] as const) {
      changeSettings({ soft: false, softRadius: remembered });
      const shape = { kind: 'cube', size } as const;
      session.execute({ name: 'object.add', params: { shape, position: [0, 0, 0] } });
      startEditing(session, 'faces');
      use('soft');
      expect(useUi.getState().settings.soft).toBe(true);
      expect(reach()).toBe(expected);
      // The same when it was on before.
      changeSettings({ softRadius: remembered });
      fitReach(session);
      expect(reach()).toBe(expected);
      stopEditing(session);
    }
    changeSettings({ soft: false, softRadius: 0.5 });
  });

  it('explains tools that belong to the other mode', () => {
    use('merge');
    expect(notice()).toMatchObject({ kind: 'wrongMode', needed: 'edit', tool: { id: 'merge' } });
    use('editFaces');
    expect(notice()).toBeNull();
    use('duplicate');
    expect(notice()).toMatchObject({ kind: 'wrongMode', needed: 'object' });
    expect(session.objects()).toHaveLength(1);
  });

  it('shows only the tools that can be used', () => {
    const ids = (isEditing: boolean) =>
      visibleTools(tools, 'advanced', isEditing).map(({ id }) => id);
    expect(ids(true)).toEqual(expect.arrayContaining(['extrude', 'merge', 'move', 'smoothLook']));
    expect(ids(true)).not.toContain('addCube');
    expect(ids(false)).toEqual(expect.arrayContaining(['addCube', 'join', 'move', 'editFaces']));
    expect(ids(false)).not.toContain('extrude');
  });

  it('goes back to moving when the chosen tool needs parts', () => {
    expect(usableTool('extrude', true)).toBe('extrude');
    expect(usableTool('extrude', false)).toBe('move');
    expect(usableTool('bisect', false)).toBe('move');
    expect([usableTool('weld', false), usableTool('rip', false)]).toEqual(['move', 'move']);
    expect(usableTool('measure', false)).toBe('measure');
    // And these need whole objects.
    expect([usableTool('place', true), usableTool('align', true)]).toEqual(['move', 'move']);
    expect([usableTool('place', false), usableTool('align', false)]).toEqual(['place', 'align']);
  });

  it('goes back to the box when the chosen way to select is chosen again', () => {
    const active = () => useUi.getState().activeTool;
    const isOn = (id: string) =>
      tools.find((tool) => tool.id === id)?.isOn?.(useUi.getState(), null);
    useUi.getState().changeSettings({ level: 'advanced' });
    use('lassoSelect');
    expect([active(), isOn('lassoSelect'), isOn('brushSelect')]).toEqual([
      ...(['lassoSelect', true, false] as const),
    ]);
    // It is still selecting.
    expect(isOn('select')).toBe(true);
    use('brushSelect');
    expect(active()).toBe('brushSelect');
    use('brushSelect');
    expect(active()).toBeNull();
  });
});
