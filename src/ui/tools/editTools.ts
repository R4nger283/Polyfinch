/** Tools for the points, edges and faces of one object. `registry.ts` adds them to the others. */
import {
  CoreError,
  type AxisSide,
  type Command,
  type CommandName,
  type CoreSession,
  type EditInfo,
  type ElementKind,
  type ObjectInfo,
  type SelectBy,
} from '../../session';
import * as icons from '../icons';
import { useUi, type Cleanup } from '../state/store';
import { watchLinks } from './links';
import type { ToolDefinition } from './registry';
import { refineObjects } from './refining';
import { sew } from './seams';
import { changeSomething, idsWhere, refusePictures, selectedIds } from './selected';
import type { Shortcut } from './shortcuts';

/** Everything but what the tool does. */
type Looks = Omit<ToolDefinition, 'i18nKey' | 'tutorialId' | 'level' | 'run'> &
  Partial<Pick<ToolDefinition, 'level'>>;

export function defineTool(looks: Looks, run: (session: CoreSession) => void): ToolDefinition {
  const key = `tool.${looks.id}`;
  return {
    ...{ i18nKey: key, tutorialId: key, level: 'basic' as const },
    ...looks,
    run({ session }) {
      run(session);
    },
  };
}

/** Works on whatever is selected while editing, so the command needs no more than its numbers. */
export function partsTool(
  id: string,
  shortcut: Shortcut,
  icon: ToolDefinition['icon'],
  command: Command,
  group: ToolDefinition['group'] = 'parts',
  level: ToolDefinition['level'] = 'basic',
): ToolDefinition {
  return defineTool(
    { id, command: command.name, icon, shortcut, group, level, mode: 'edit' },
    (session) => {
      changeSomething(session, command);
    },
  );
}

/** For whole objects. */
function objectsTool(
  id: string,
  shortcut: Shortcut,
  icon: ToolDefinition['icon'],
  command: CommandName,
  group: ToolDefinition['group'],
  build: (objects: number[]) => Command,
): ToolDefinition {
  return defineTool({ id, command, icon, shortcut, group, mode: 'object' }, (session) => {
    changeSomething(session, build(selectedIds(session)));
  });
}

/** Chooses what clicks select. Outside of the editing mode it begins with that. */
function kindTool(
  id: string,
  kind: ElementKind,
  code: string,
  icon: ToolDefinition['icon'],
): ToolDefinition {
  return defineTool(
    {
      ...{ id, command: 'edit.selectKind', icon, shortcut: { code }, group: 'kind' },
      isOn: (_, edited) => edited?.kind === kind,
    },
    (session) => {
      if (session.editInfo()) {
        session.execute({ name: 'edit.selectKind', params: { kind } });
        useUi.getState().rememberKind(kind);
      } else startEditing(session, kind);
    },
  );
}

function selectTool(id: string, by: SelectBy, shortcut: Shortcut, icon: ToolDefinition['icon']) {
  const command: Command = { name: 'edit.selectBy', params: { by } };
  return partsTool(id, shortcut, icon, command, 'selecting');
}

/** Repairs what is hard to see, so it says how much it has found. */
function cleanupTool(
  id: Cleanup,
  shortcut: Shortcut,
  icon: ToolDefinition['icon'],
  command: Command,
  count: (before: EditInfo, after: EditInfo) => number,
): ToolDefinition {
  return defineTool(
    { id, command: command.name, icon, shortcut, group: 'cleanup', mode: 'edit' },
    (session) => {
      const before = session.editInfo();
      session.execute(command);
      const after = session.editInfo();
      if (!before || !after) return;
      useUi.getState().notify({ kind: 'cleaned', tool: id, count: count(before, after) });
    },
  );
}

/** Curved surfaces or flat faces: of what is selected, otherwise of the whole object. */
function lookTool(
  id: string,
  smooth: boolean,
  code: string,
  icon: ToolDefinition['icon'],
): ToolDefinition {
  return defineTool(
    { id, command: 'object.setSmooth', icon, shortcut: { code, shift: true }, group: 'surface' },
    (session) => {
      if (session.editInfo()) session.execute({ name: 'mesh.setSmooth', params: { smooth } });
      else {
        const objects = selectedIds(session);
        changeSomething(session, { name: 'object.setSmooth', params: { objects, smooth } });
      }
    },
  );
}

/**
 * Where something is selected, seen along the object's own X axis: what was shaped last is what
 * the other side should get. If that says nothing, as after a cut through the middle, the side
 * that reaches further: the other one may be empty.
 */
function sideInUse(session: CoreSession): AxisSide {
  const edited = session.editInfo();
  const object = session.objects().find(({ id }) => id === edited?.object);
  if (!object) return 'positive';
  const larger = object.localMax[0] < -object.localMin[0] - 1e-6 ? 'negative' : 'positive';
  if (!edited?.middle) return larger;
  const { position, rotation } = object.transform;
  const [x, y, z, w] = rotation;
  const right = [1 - 2 * (y * y + z * z), 2 * (x * y + z * w), 2 * (x * z - y * w)];
  const across = edited.middle.map(
    (value, axis) => (value - (position[axis] ?? 0)) * (right[axis] ?? 0),
  );
  const place = across.reduce((sum, value) => sum + value);
  if (Math.abs(place) < 1e-5) return larger;
  return place < 0 ? 'negative' : 'positive';
}

/** Begins with the selected object, or with the only one that there is. */
export function startEditing(session: CoreSession, kind: ElementKind): void {
  const chosen = selectedIds(session);
  const isModel = ({ visible, image }: ObjectInfo) => visible && !image;
  const candidates = chosen.length > 0 ? chosen : idsWhere(session, isModel);
  const [object] = candidates;
  if (object === undefined || candidates.length > 1) {
    throw new CoreError('selection.notOne', 'error.selection.notOne');
  }
  session.execute({ name: 'edit.start', params: { object, kind } });
  useUi.getState().rememberKind(kind);
}

export function stopEditing(session: CoreSession): void {
  if (session.editInfo()) session.execute({ name: 'edit.stop', params: {} });
}

export const editTools: readonly ToolDefinition[] = [
  defineTool(
    {
      ...{ id: 'editMode', command: 'edit.start', icon: icons.EditModeIcon, group: 'mode' },
      ...{ shortcut: { code: 'Tab' }, isInToolbar: false, alsoAt: ['mode.edit', 'mode.object'] },
      isOn: (_, edited) => edited !== null,
    },
    (session) => {
      if (session.editInfo()) stopEditing(session);
      else startEditing(session, useUi.getState().elementKind);
    },
  ),
  kindTool('editPoints', 'points', 'Digit1', icons.PointsIcon),
  kindTool('editEdges', 'edges', 'Digit2', icons.EdgesIcon),
  kindTool('editFaces', 'faces', 'Digit3', icons.FacesIcon),

  partsTool('subdivide', { code: 'KeyB' }, icons.SubdivideIcon, {
    ...{ name: 'mesh.subdivide', params: { cuts: 1 } },
  }),
  partsTool('merge', { code: 'KeyJ' }, icons.MergeIcon, { name: 'mesh.merge', params: {} }),
  partsTool('fill', { code: 'KeyO' }, icons.FillIcon, { name: 'mesh.fill', params: {} }),
  partsTool('bridge', { code: 'KeyB', shift: true }, icons.BridgeIcon, {
    ...{ name: 'mesh.bridge', params: {} },
  }),
  partsTool('dissolve', { code: 'KeyC' }, icons.DissolveIcon, {
    ...{ name: 'mesh.dissolve', params: {} },
  }),

  defineTool(
    {
      ...{ id: 'symmetrize', command: 'mesh.symmetrize', icon: icons.SymmetrizeIcon },
      ...{ shortcut: { code: 'KeyX', shift: true }, group: 'parts', mode: 'edit' },
    },
    (session) => {
      const params = { axis: 'x' as const, keep: sideInUse(session) };
      session.execute({ name: 'mesh.symmetrize', params });
    },
  ),

  selectTool('selectLinked', 'linked', { code: 'KeyL', shift: true }, icons.SelectLinkedIcon),
  selectTool('selectLoop', 'loop', { code: 'KeyV', shift: true }, icons.SelectLoopIcon),
  {
    ...selectTool('selectRing', 'ring', { code: 'KeyY', shift: true }, icons.SelectRingIcon),
    level: 'advanced',
  },
  selectTool('selectInvert', 'invert', { code: 'KeyI', shift: true }, icons.SelectInvertIcon),
  selectTool('selectMore', 'more', { code: 'PageUp' }, icons.SelectMoreIcon),
  selectTool('selectLess', 'less', { code: 'PageDown' }, icons.SelectLessIcon),

  lookTool('smoothLook', true, 'KeyP', icons.SmoothIcon),
  lookTool('flatLook', false, 'KeyK', icons.FlatIcon),
  defineTool(
    {
      ...{ id: 'smoothByAngle', command: 'object.smoothByAngle', icon: icons.SmoothByAngleIcon },
      ...{ shortcut: { code: 'KeyM', ctrl: true }, group: 'surface' },
      ...{ mode: 'object', level: 'advanced' },
    },
    (session) => {
      // The sides of a cylinder with twelve of them are still round then.
      const params = { objects: selectedIds(session), angle: Math.PI / 6 };
      const { changedMeshes } = session.execute({ name: 'object.smoothByAngle', params });
      // Nothing bends that much, or it was done before. The panel offers the angle all the same.
      if (changedMeshes.length === 0) useUi.getState().notify({ kind: 'nothingByAngle' });
    },
  ),
  defineTool(
    {
      ...{ id: 'refine', command: 'object.refine', icon: icons.RefineIcon },
      ...{ shortcut: { code: 'F8', shift: true }, group: 'surface' },
      ...{ mode: 'object', level: 'advanced' },
    },
    (session) => {
      refusePictures(session);
      void refineObjects(session, selectedIds(session));
    },
  ),
  partsTool(
    'markSharp',
    { code: 'KeyK', ctrl: true },
    icons.MarkSharpIcon,
    { name: 'mesh.markSharp', params: { sharp: true } },
    'surface',
    'advanced',
  ),
  partsTool(
    'clearSharp',
    { code: 'KeyL', ctrl: true },
    icons.ClearSharpIcon,
    { name: 'mesh.markSharp', params: { sharp: false } },
    'surface',
    'advanced',
  ),
  defineTool(
    {
      ...{ id: 'markSeam', command: 'mesh.setSeam', icon: icons.MarkSeamIcon },
      ...{ shortcut: { code: 'F9', shift: true }, group: 'surface' },
      ...{ mode: 'edit', level: 'advanced' },
    },
    (session) => {
      sew(session, true);
    },
  ),
  defineTool(
    {
      ...{ id: 'clearSeam', command: 'mesh.setSeam', icon: icons.ClearSeamIcon },
      ...{ shortcut: { code: 'F9', ctrl: true }, group: 'surface' },
      ...{ mode: 'edit', level: 'advanced' },
    },
    (session) => {
      sew(session, false);
    },
  ),
  partsTool(
    'fixFacing',
    { code: 'KeyN', shift: true },
    icons.FixFacingIcon,
    { name: 'mesh.fixFacing', params: {} },
    'surface',
  ),
  partsTool(
    'flipFacing',
    { code: 'KeyF', shift: true },
    icons.FlipFacingIcon,
    { name: 'mesh.flip', params: {} },
    'surface',
    'advanced',
  ),
  partsTool(
    'separate',
    { code: 'KeyA', shift: true },
    icons.SeparateIcon,
    { name: 'mesh.separate', params: {} },
    'surface',
  ),

  cleanupTool(
    'closeHoles',
    { code: 'KeyC', shift: true },
    icons.CloseHolesIcon,
    { name: 'mesh.closeHoles', params: {} },
    (before, after) => after.faces - before.faces,
  ),
  cleanupTool(
    'mergeNear',
    { code: 'KeyJ', shift: true },
    icons.MergeNearIcon,
    { name: 'mesh.mergeNear', params: { distance: 0.0001 } },
    (before, after) => before.points - after.points,
  ),
  cleanupTool(
    'dissolveFlat',
    { code: 'KeyD', shift: true },
    icons.DissolveFlatIcon,
    // Five degrees.
    { name: 'mesh.dissolveFlat', params: { angle: Math.PI / 36 } },
    (before, after) => before.edges - after.edges,
  ),
  partsTool(
    'unsubdivide',
    { code: 'KeyX', ctrl: true, shift: true },
    icons.UnsubdivideIcon,
    { name: 'mesh.unsubdivide', params: { cuts: 1 } },
    'cleanup',
  ),
  cleanupTool(
    'deleteLoose',
    { code: 'Delete', shift: true },
    icons.DeleteLooseIcon,
    { name: 'mesh.deleteLoose', params: {} },
    (before, after) => before.points + before.edges - after.points - after.edges,
  ),

  objectsTool(
    'join',
    { code: 'KeyJ', ctrl: true },
    icons.JoinIcon,
    'object.join',
    'together',
    // The first one keeps its name and its place in the list.
    (objects) => ({ name: 'object.join', params: { objects, into: objects[0] ?? 0 } }),
  ),
  objectsTool(
    'originToBase',
    { code: 'KeyM', shift: true },
    icons.OriginBaseIcon,
    'object.setOrigin',
    'origin',
    (objects) => ({ name: 'object.setOrigin', params: { objects, at: 'base' } }),
  ),
  objectsTool(
    'originToCenter',
    { code: 'KeyO', shift: true },
    icons.OriginCenterIcon,
    'object.setOrigin',
    'origin',
    (objects) => ({ name: 'object.setOrigin', params: { objects, at: 'center' } }),
  ),
  defineTool(
    {
      ...{ id: 'applyTransform', command: 'object.applyTransform', group: 'transform' },
      ...{ shortcut: { code: 'KeyA', ctrl: true, shift: true }, icon: icons.ApplyTransformIcon },
      ...{ level: 'advanced', mode: 'object' },
    },
    (session) => {
      // Not the position: its place in the world is what most people still want to read.
      const params = { objects: selectedIds(session), rotation: true, scale: true };
      watchLinks(session, () => session.execute({ name: 'object.applyTransform', params }));
    },
  ),
  // For everybody and in both modes, unlike making such copies: a file can bring them along, and
  // what others change together is noticed only while editing.
  defineTool(
    {
      ...{ id: 'makeUnique', command: 'object.makeUnique', group: 'sharing' },
      ...{ shortcut: { code: 'KeyU', ctrl: true, shift: true }, icon: icons.MakeUniqueIcon },
    },
    (session) => {
      session.execute({ name: 'object.makeUnique', params: { objects: selectedIds(session) } });
    },
  ),
];
