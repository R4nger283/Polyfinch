import { readdirSync, readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { tools } from '../ui/tools/registry';
import { noProgress, parseProgress, serializeProgress, stepToResume } from './progress';
import { isTarget, otherTargets, revealersOf } from './targets';

it('progress survives being written, and damage', () => {
  const progress = {
    completed: ['01-arayuz'],
    current: { lesson: '02-masa', version: 3, step: 'yassilt' },
  };
  expect(parseProgress(serializeProgress(progress))).toEqual(progress);
  for (const broken of [null, '', '{', '[]', '3', '{"completed":7,"current":[]}']) {
    expect(parseProgress(broken)).toEqual(noProgress);
  }
  expect(parseProgress('{"completed":["a",4],"current":{"lesson":"b"}}')).toEqual({
    ...{ completed: ['a'], current: null },
  });
});

it('a lesson goes on only with the same version and a step that still exists', () => {
  const lesson = { id: '02-masa', version: 3, steps: [{ id: 'a' }, { id: 'b' }] };
  const left = (version: number, step: string, id = lesson.id) =>
    stepToResume({ completed: [], current: { lesson: id, version, step } }, lesson);
  expect([left(3, 'b'), left(2, 'b'), left(3, 'gone'), left(3, 'b', '01')]).toEqual([1, 0, 0, 0]);
  expect(stepToResume(noProgress, lesson)).toBe(0);
});

it('everything that lessons may point at besides tools is in the interface', () => {
  const root = new URL('../ui/', import.meta.url);
  const source = readdirSync(root, { recursive: true, encoding: 'utf8' })
    .filter((name) => name.endsWith('.tsx'))
    .map((name) => readFileSync(new URL(name.replaceAll('\\', '/'), root), 'utf8'))
    .join('\n');
  for (const [id, proof] of Object.entries(otherTargets)) {
    expect([id, source.includes(proof)]).toEqual([id, true]);
  }
});

it('knows what is on the screen and behind what it hides', () => {
  const ids = [
    ...['tool.addCube', 'edit.undo', 'object.size.x', 'scene.object.@a', 'view.top'],
    ...['effect.2.on', 'object.text.words', 'print.export'],
    ...['color.ready.navy', 'color.plain', 'color.mix', 'material.gold', 'materials.glow'],
    ...['material.brick', 'texture.turn', 'texture.width'],
  ];
  expect(ids.filter((id) => !isTarget(id, tools))).toEqual([]);
  expect(['tool.addCar', 'object.size', 'x'].filter((id) => isTarget(id, tools))).toEqual([]);

  const beginner = { level: 'basic', isEditing: false } as const;
  const reveal = (id: string, situation = {}) =>
    revealersOf(id, tools, { ...beginner, ...situation });
  expect(reveal('tool.inset')).toEqual(['mode.edit']);
  expect(reveal('tool.addCube', { isEditing: true })).toEqual(['mode.object']);
  expect(reveal('tool.addIcosphere')).toEqual(['level.switch']);
  expect(reveal('tool.addIcosphere', { level: 'advanced' })).toEqual(['tool.moreShapes']);
  expect(reveal('tool.smoothLook')).toEqual(['panel.properties']);
  expect(reveal('tool.save')).toEqual(['menu.file']);
  expect(reveal('object.size.x')).toEqual(['panel.properties']);
  expect(reveal('texture.turn')).toEqual(['panel.properties']);
  expect(reveal('tool.mirrorEffect')).toEqual(['tool.addEffect', 'panel.properties']);
  expect(reveal('effect.1.level')).toEqual(['effect.1.settings', 'panel.properties']);
  expect(reveal('color.ready.navy')).toEqual(['panel.properties']);
  expect(reveal('material.gold')).toEqual(['panel.properties']);
  expect(reveal('tool.mixColor')).toEqual(['panel.properties']);
  expect(reveal('color.mix')).toEqual(['tool.mixColor', 'panel.properties']);
  expect(reveal('materials.glow')).toEqual(['level.switch']);
  expect(reveal('materials.glow', { level: 'advanced' })).toEqual(['panel.properties']);
  expect(reveal('print.export')).toEqual(['menuItem.printCheck', 'menu.file']);
  expect(reveal('viewport.canvas')).toEqual([]);
});
