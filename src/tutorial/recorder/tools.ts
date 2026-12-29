/** Which button, key or field an author has used, told from what the core has carried out. */
import type { Command, ElementKind, LookChange, Paint } from '../../session';
import { readyColors } from '../../ui/color/readyColors';
import { changeOf, readyMaterials } from '../../ui/color/readyMaterials';
import { tools, type ToolDefinition } from '../../ui/tools/registry';
import type { Facts } from '../types';
import type { Entry } from './log';

const kindTools: Record<ElementKind, string> = {
  ...{ points: 'editPoints', edges: 'editEdges', faces: 'editFaces' },
};

const capital = (word: string) => word.charAt(0).toUpperCase() + word.slice(1);

/** Where the registry has several tools for a command, or names another one. */
function idOf({ name, params }: Command): string | undefined {
  switch (name) {
    case 'object.add':
      return `add${capital(params.shape.kind)}`;
    case 'object.delete':
    case 'mesh.delete':
      return 'delete';
    case 'object.setVisible':
      return params.visible ? 'showHidden' : 'hide';
    case 'object.setOrigin':
      return `originTo${capital(params.at)}`;
    case 'object.setSmooth':
    case 'mesh.setSmooth':
      return params.smooth ? 'smoothLook' : 'flatLook';
    case 'modifier.add':
      return `${params.modifier.kind}Effect`;
    case 'edit.selectKind':
      return kindTools[params.kind];
    case 'edit.selectBy':
      return `select${capital(params.by)}`;
    // Clicked in the 3D view, in the list or at the top of the window.
    case 'selection.set':
    case 'edit.select':
    case 'edit.start':
    case 'edit.stop':
      return undefined;
    default:
      return tools.find(({ command }) => command === name)?.id;
  }
}

/** Null when it was no tool, or one that this version does not know. */
export function toolOf({ command, tool }: Entry): ToolDefinition | null {
  // A colour is dragged onto the model from the properties, whatever tool is on.
  const isPulled = paintOf(command) !== null && tool !== 'takeColor';
  const id = (isPulled ? null : tool) ?? idOf(command);
  return tools.find((candidate) => candidate.id === id) ?? null;
}

const paintOf = (command: Command): Paint | null =>
  command.name === 'object.setMaterial' || command.name === 'mesh.setMaterial'
    ? command.params.paint
    : null;

/** The button in the properties that paints like this; null when the author has mixed a colour. */
function swatchOf(paint: Paint): string | null {
  if (paint === 'plain') return 'color.plain';
  if ('pattern' in paint) return `material.${paint.pattern}`;
  if (!('change' in paint)) return null;
  // What the core gives back may name more than was asked for, but then without a value.
  const isSame = (asked: LookChange) =>
    (
      ['color', 'metallic', 'roughness', 'transparency', 'glow', 'glowColor', 'texture'] as const
    ).every((part) => (paint.change[part] ?? null) === (asked[part] ?? null));
  const material = readyMaterials.find((it) => isSame(changeOf(it)));
  if (material) return `material.${material.key}`;
  const color = readyColors.find((it) => isSame({ color: it.color }));
  return color ? `color.ready.${color.id}` : null;
}

const canvas = 'viewport.canvas';
const letters = ['x', 'y', 'z'] as const;

/** The fields of the properties whose numbers are other ones now. */
function fieldsOf(entry: Entry): string[] {
  const { command, before, after } = entry;
  const groups = {
    'object.setSize': 'size',
    'object.setPosition': 'position',
    'object.setRotation': 'rotation',
  } as const;
  if (!(command.name in groups)) return [];
  const { name, params } = command as Extract<Command, { name: keyof typeof groups }>;
  const valuesIn = ({ objects }: Facts) => {
    const object = objects.find(({ id }) => id === params.object);
    if (name === 'object.setSize') return object?.size;
    return name === 'object.setPosition' ? object?.transform.position : object?.degrees;
  };
  const [old, now] = [valuesIn(before), valuesIn(after)];
  return letters.flatMap((letter, axis) =>
    Math.abs((now?.[axis] ?? 0) - (old?.[axis] ?? 0)) > 1e-5
      ? [`object.${groups[name]}.${letter}`]
      : [],
  );
}

/** Values of `data-tutorial-id` in the order in which they are used, for one entry. */
function usedFor(entry: Entry): string[] {
  const { name } = entry.command;
  if (entry.tool === null) {
    if (name === 'edit.start') return ['mode.edit'];
    if (name === 'edit.stop') return ['mode.object'];
    if (name === 'selection.set' || name === 'edit.select') return [canvas];
    const fields = fieldsOf(entry);
    if (fields.length > 0) return fields;
  }
  const paint = paintOf(entry.command);
  if (paint && entry.tool !== 'takeColor') {
    const swatch = swatchOf(paint);
    if (!swatch) return ['tool.mixColor', 'color.mix'];
    return entry.tool === null ? [swatch] : [swatch, canvas];
  }
  const tool = toolOf(entry);
  return [...(tool ? [tool.tutorialId] : []), ...(entry.tool === null ? [] : [canvas])];
}

/** `isClickedFirst`: something has to be selected in the 3D view before. */
export function highlightOf(entries: readonly Entry[], isClickedFirst: boolean): string[] {
  const used = new Set(entries.flatMap(usedFor));
  // The tool comes first, and a drag selects what it takes hold of.
  if (used.delete(canvas)) return [...used, canvas];
  return isClickedFirst ? [canvas, ...used] : [...used];
}
