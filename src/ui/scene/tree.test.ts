import { describe, expect, it } from 'vitest';
import type { GroupInfo } from '../../session';
import { objectInfo } from '../../viewport/testing';
import { filterTree, sceneTree, selectedGroup, type SceneNode } from './tree';

const group = (id: number, parent: number | null = null): GroupInfo => ({
  id,
  name: { key: 'object.group', custom: `G${String(id)}`, number: 1 },
  parent,
});
/** Objects as numbers, groups as `[id, …children]`. */
const outline = (nodes: readonly SceneNode[]): unknown[] =>
  nodes.map((node) =>
    node.kind === 'object' ? node.object.id : [node.group.id, ...outline(node.children)],
  );

const groups = [group(10, 11), group(11)];
const objects = [
  objectInfo(1),
  objectInfo(2, { group: 11 }),
  objectInfo(3),
  objectInfo(4, { group: 10, visible: false }),
  objectInfo(5, { group: 10 }),
];
const tree = sceneTree(objects, groups);

describe('sceneTree', () => {
  it('puts a group where its first object is', () => {
    expect(outline(tree)).toEqual([1, [11, 2, [10, 4, 5]], 3]);
    const [, outer] = tree;
    const members = outer?.kind === 'group' ? outer.members.map(({ id }) => id) : [];
    expect(members).toEqual([2, 4, 5]);
    expect(outline(sceneTree(objects, []))).toEqual([1, 2, 3, 4, 5]);
  });
});

describe('filterTree', () => {
  const named = (wanted: number) => (node: SceneNode) =>
    (node.kind === 'object' ? node.object.id : node.group.id) === wanted;
  const all = () => true;

  it('keeps the groups around what fits, and everything in a group that fits', () => {
    expect(outline(filterTree(tree, named(5), all))).toEqual([[11, [10, 5]]]);
    expect(outline(filterTree(tree, named(10), all))).toEqual([[11, [10, 4, 5]]]);
    expect(outline(filterTree(tree, named(10), ({ visible }) => visible))).toEqual([[11, [10, 5]]]);
    expect(filterTree(tree, named(99), all)).toEqual([]);
  });
});

describe('selectedGroup', () => {
  const selecting = (...ids: number[]) => {
    const chosen = objects.map((object) => ({ ...object, selected: ids.includes(object.id) }));
    return selectedGroup(sceneTree(chosen, groups), ids.length)?.group.id;
  };

  it('needs all that can be seen of the group and nothing else', () => {
    expect(selecting(2, 5)).toBe(11);
    expect(selecting(1, 2, 5)).toBeUndefined();
    expect(selecting(4, 5)).toBeUndefined();
    // One object is more likely meant as itself.
    expect(selecting(5)).toBeUndefined();
  });
});
