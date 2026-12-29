import type { TFunction } from 'i18next';
import type {
  LookChange,
  MapKind,
  MaterialId,
  MaterialInfo,
  MaterialLook,
  ObjectInfo,
  Texture,
  TextureChange,
} from '../../session';
import { objectName } from '../scene/objectName';
import { readyColors } from './readyColors';
import { changeOf, readyMaterials, type ReadyMaterial } from './readyMaterials';

/** The colour of a surface that shows its picture as it is. */
export const UNTINTED = '#ffffff';

/** What these are painted with, each material once; null stands for plain. */
export function materialsOf(objects: readonly ObjectInfo[]): (MaterialId | null)[] {
  const all = objects.filter(({ image }) => !image).map(({ materials }) => materials);
  return [...new Set(all.flatMap((slots) => (slots.length > 0 ? slots : [null])))];
}

/** On a new surface, and again as soon as the picture that says it for every place is gone. */
const usual = { roughness: 0.5, metallic: 0, glow: 0 } as const;

/** As the core does it when something is painted: a light that goes out forgets its colour. */
export function changed(look: MaterialLook, change: LookChange): MaterialLook {
  const { glowColor: before, texture: old, ...rest } = look;
  const { glowColor: chosen, texture: other, ...numbers } = change;
  const texture = other ? changedTexture(old, other) : old;
  const kinds = ['roughness', 'metallic', 'glow'] as const;
  const gone = kinds.filter((it) => hasMap(old, it) && !hasMap(texture, it));
  const next = { ...Object.fromEntries(gone.map((it) => [it, usual[it]])), ...numbers };
  const glowColor = chosen ?? (next.glow === 0 ? undefined : before);
  return {
    ...{ ...rest, ...next },
    ...(glowColor !== undefined && { glowColor }),
    ...(texture && { texture }),
  };
}

const hasMap = (texture: Texture | undefined, kind: MapKind) => texture?.maps?.[kind] !== undefined;

function changedTexture(old: Texture | undefined, change: TextureChange): Texture | undefined {
  if (change === 'remove') return undefined;
  if ('put' in change) return change.put;
  if (!old) return undefined;
  if ('removeMap' in change) {
    return { ...old, maps: { ...old.maps, [change.removeMap]: undefined } };
  }
  const [width, height] = old.size;
  const { width: wide = width, turn = old.turn, shift = old.shift } = change.adjust;
  return { ...old, size: [wide, height * (wide / width)], turn, shift };
}

const numbers = ['color', 'metallic', 'roughness', 'transparency', 'glow', 'glowColor'] as const;

/** Whether nothing would become different. */
export function hasAlready(look: MaterialLook, change: LookChange): boolean {
  const next = changed(look, change);
  const isSamePicture = JSON.stringify(look.texture) === JSON.stringify(next.texture);
  return isSamePicture && numbers.every((it) => look[it] === next[it]);
}

/** The colours of these materials that are not among the ready ones, each of them once. */
export function otherColors(materials: readonly MaterialInfo[]): string[] {
  const ready = new Set<string>(readyColors.map(({ color }) => color));
  const all = new Set(materials.map(({ look }) => look.color));
  return [...all].filter((color) => !ready.has(color));
}

/** Which of the ready materials it is, in whatever colour if that one comes in all of them. */
export function readyOne(look: MaterialLook): (typeof readyMaterials)[number] | undefined {
  const found = readyMaterials.filter((it: ReadyMaterial) => hasAlready(look, changeOf(it)));
  // Stone is as dull as matte paint, only that it has a colour of its own.
  return found.find((it) => 'color' in it.look) ?? found[0];
}

/** The name that somebody gave it, or in words what it is: "Gold", "Plastic, red". */
export function materialName(t: TFunction, { name, look, pattern }: MaterialInfo): string {
  if (name.custom !== null) return objectName(t, name);
  const known = readyColors.find(({ color }) => color === look.color);
  const plain = known ? t(`color.ready.${known.id}`) : look.color;
  if (pattern) {
    const kind = t(`material.${pattern}`);
    if (look.color === UNTINTED) return kind;
    return t('materials.inColor', { material: kind, color: plain });
  }
  const color = look.texture ? t('materials.pictured') : plain;
  const ready = readyOne(look);
  if (!ready) return color;
  const kind = t(`material.${ready.key}`);
  return 'color' in ready.look ? kind : t('materials.inColor', { material: kind, color });
}
