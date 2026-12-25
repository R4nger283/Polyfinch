/** The scene as the list shows it: objects inside their groups, groups inside each other. */
import type { GroupId, GroupInfo, ObjectInfo } from '../../session';

export interface ObjectNode {
  kind: 'object';
  object: ObjectInfo;
}
export interface GroupNode {
  kind: 'group';
  group: GroupInfo;
  children: SceneNode[];
  /** All objects in it, also those in groups inside it and those that a filter leaves out. */
  members: ObjectInfo[];
}
export type SceneNode = ObjectNode | GroupNode;

/** A group stands where its oldest object would stand, so that grouping moves little. */
export function sceneTree(
  objects: readonly ObjectInfo[],
  groups: readonly GroupInfo[],
): SceneNode[] {
  const infos = new Map(groups.map((group) => [group.id, group]));
  const nodes = new Map<GroupId, GroupNode>();
  const roots: SceneNode[] = [];

  function nodeOf(id: GroupId): GroupNode | undefined {
    const known = nodes.get(id);
    const group = infos.get(id);
    if (known || !group) return known;
    const node: GroupNode = { kind: 'group', group, children: [], members: [] };
    nodes.set(id, node);
    childrenOf(group.parent).push(node);
    return node;
  }
  const childrenOf = (id: GroupId | null) =>
    (id === null ? undefined : nodeOf(id)?.children) ?? roots;

  for (const object of objects) {
    childrenOf(object.group).push({ kind: 'object', object });
    for (let id = object.group; id !== null; id = infos.get(id)?.parent ?? null) {
      nodeOf(id)?.members.push(object);
    }
  }
  return roots;
}

/** Leaves out what does not fit. A group whose name fits shows everything in it. */
export function filterTree(
  nodes: readonly SceneNode[],
  hasName: (node: SceneNode) => boolean,
  isWanted: (object: ObjectInfo) => boolean,
): SceneNode[] {
  return nodes.flatMap((node): SceneNode[] => {
    if (node.kind === 'object') return hasName(node) && isWanted(node.object) ? [node] : [];
    const children = filterTree(node.children, hasName(node) ? () => true : hasName, isWanted);
    return children.length > 0 ? [{ ...node, children }] : [];
  });
}

/** The group that is selected as a whole; the outermost one if several fit. */
export function selectedGroup(nodes: readonly SceneNode[], count: number): GroupNode | null {
  if (count < 2) return null;
  for (const node of nodes) {
    if (node.kind !== 'group') continue;
    // A click selects only what can be seen of a group.
    const visible = node.members.filter((member) => member.visible);
    if (visible.length === count && visible.every((member) => member.selected)) return node;
    const inner = selectedGroup(node.children, count);
    if (inner) return inner;
  }
  return null;
}
