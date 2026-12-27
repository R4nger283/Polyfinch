import type { TFunction } from 'i18next';
import type { LookChange, MaterialId, MaterialInfo, MaterialLook, ObjectInfo } from '../../session';
import { objectName } from '../scene/objectName';
import { readyColors } from './readyColors';
import { changeOf, readyMaterials, type ReadyMaterial } from './readyMaterials';

/** What these are painted with, each material once; null stands for plain. */
export function materialsOf(objects: readonly ObjectInfo[]): (MaterialId | null)[] {
  const all = objects.filter(({ image }) => !image).map(({ materials }) => materials);
  return [...new Set(all.flatMap((slots) => (slots.length > 0 ? slots : [null])))];
}

/** As the core does it when something is painted: a light that goes out forgets its colour. */
export function changed(look: MaterialLook, change: LookChange): MaterialLook {
  const { glowColor: before, ...rest } = look;
  const { glowColor = change.glow === 0 ? undefined : before, ...next } = change;
  return { ...rest, ...next, ...(glowColor !== undefined && { glowColor }) };
}

const numbers = ['color', 'metallic', 'roughness', 'transparency', 'glow', 'glowColor'] as const;

/** Whether nothing would become different. */
export function hasAlready(look: MaterialLook, change: LookChange): boolean {
  const next = changed(look, change);
  return numbers.every((it) => look[it] === next[it]);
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
export function materialName(t: TFunction, { name, look }: MaterialInfo): string {
  if (name.custom !== null) return objectName(t, name);
  const known = readyColors.find(({ color }) => color === look.color);
  const color = known ? t(`color.ready.${known.id}`) : look.color;
  const ready = readyOne(look);
  if (!ready) return color;
  const kind = t(`material.${ready.key}`);
  return 'color' in ready.look ? kind : t('materials.inColor', { material: kind, color });
}
