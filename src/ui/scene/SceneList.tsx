import { Box, ChevronDown, Eye, EyeOff, Folder, Image, Link2, Lock } from 'lucide-react';
import { memo, useEffect, useRef, useState, type MouseEvent, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import type { Command, CoreSession, GroupId, ObjectId, ObjectInfo, SceneId } from '../../session';
import { TextField } from '../components/ValueField';
import { matchesSearch } from '../i18n/search';
import { useUi } from '../state/store';
import { tools, visibleTools, type ToolContext } from '../tools/registry';
import { attempt } from '../tools/runTool';
import { ToolButton } from '../tools/ToolButton';
import { useEditing } from '../tools/useEditing';
import { objectName } from './objectName';
import { filterTree, type GroupNode, type SceneNode } from './tree';

interface SceneListProps {
  session: CoreSession;
  context: ToolContext | null;
  objects: readonly ObjectInfo[];
  tree: readonly SceneNode[];
}

const states = ['all', 'visible', 'hidden', 'selected'] as const;
type State = (typeof states)[number];

/** Every object by name, inside its groups, with an eye that hides it or shows it again. */
export function SceneList({ session, context, objects, tree }: SceneListProps) {
  const { t } = useTranslation();
  const level = useUi((state) => state.settings.level);
  const isEditing = useEditing(session) !== null;
  const renaming = useUi((state) => state.renaming);
  const [text, setText] = useState('');
  const [state, setState] = useState<State>('all');
  const [closed, setClosed] = useState<ReadonlySet<GroupId>>(new Set());

  const list = useSelectionInView(objects);

  const isFiltered = level === 'advanced' && (text.trim() !== '' || state !== 'all');
  const hasName = (node: SceneNode) => {
    const { id, name } = node.kind === 'object' ? node.object : node.group;
    // Whoever is typing a new name must not lose the field while doing so.
    return id === renaming || matchesSearch(objectName(t, name), text);
  };
  const isWanted = ({ visible, selected }: ObjectInfo) =>
    state === 'all' || { visible, hidden: !visible, selected }[state];
  const shown = isFiltered ? filterTree(tree, hasName, isWanted) : tree;

  function toggle(id: GroupId) {
    const next = new Set(closed);
    if (!next.delete(id)) next.add(id);
    setClosed(next);
  }
  const namesById = new Map(objects.map(({ id, name }) => [id, name]));
  const nameOf = (id: ObjectId | null) => {
    const name = id === null ? undefined : namesById.get(id);
    return name && objectName(t, name);
  };
  const rows = (nodes: readonly SceneNode[]): ReactNode =>
    nodes.map((node) =>
      node.kind === 'object' ? (
        <ObjectRow
          key={node.object.id}
          session={session}
          id={node.object.id}
          name={objectName(t, node.object.name)}
          visible={node.object.visible}
          selected={node.object.selected}
          leader={nameOf(node.object.follows)}
          isPicture={node.object.image !== undefined}
          isLocked={node.object.image?.look.locked ?? false}
        />
      ) : (
        <GroupRow
          key={node.group.id}
          {...{ session, node }}
          // What was searched for must not stay hidden in a closed group.
          isOpen={isFiltered || holds(node, renaming) || !closed.has(node.group.id)}
          onToggle={() => {
            toggle(node.group.id);
          }}
        >
          {rows(node.children)}
        </GroupRow>
      ),
    );

  return (
    <>
      {level === 'advanced' && (
        <div className="mb-2 flex gap-1.5">
          <input
            type="text"
            aria-label={t('panel.scene.search')}
            placeholder={t('panel.scene.search')}
            autoComplete="off"
            spellCheck={false}
            data-tutorial-id="scene.search"
            value={text}
            onChange={(event) => {
              setText(event.currentTarget.value);
            }}
            onKeyDown={(event) => {
              if (event.key !== 'Escape') return;
              setText('');
              event.currentTarget.blur();
            }}
            className="field"
          />
          <select
            aria-label={t('panel.scene.filter.label')}
            data-tutorial-id="scene.filter"
            value={state}
            onChange={(event) => {
              setState(states.find((name) => name === event.currentTarget.value) ?? 'all');
              event.currentTarget.blur();
            }}
            className="field w-28 shrink-0"
          >
            {states.map((name) => (
              <option key={name} value={name}>
                {t(`panel.scene.filter.${name}`)}
              </option>
            ))}
          </select>
        </div>
      )}
      {shown.length === 0 && <p className="text-soft">{t('panel.scene.nothingFound')}</p>}
      <ul ref={list} className="-mx-1 flex max-h-[22vh] flex-col gap-0.5 overflow-y-auto">
        {rows(shown)}
      </ul>
      <div className="-mx-1 mt-1 flex flex-wrap border-t border-line pt-1">
        {visibleTools(tools, level, isEditing)
          .filter((tool) => tool.group === 'scene')
          .map((tool) => (
            <ToolButton
              key={tool.id}
              {...{ tool, context }}
              iconSize={16}
              side="left"
              className="tool-row"
            />
          ))}
      </div>
    </>
  );
}

/** Something selected in the 3D view, or just added, may be further down in a long list. */
function useSelectionInView(objects: readonly ObjectInfo[]) {
  const list = useRef<HTMLUListElement>(null);
  const before = useRef(new Set<string | undefined>());
  useEffect(() => {
    const rows = [...(list.current?.querySelectorAll<HTMLElement>('[aria-pressed="true"]') ?? [])];
    const idOf = (row: HTMLElement) => row.dataset['tutorialId'];
    // The first of the new ones: of a whole group that is the group itself.
    rows.find((row) => !before.current.has(idOf(row)))?.scrollIntoView({ block: 'nearest' });
    before.current = new Set(rows.map(idOf));
  }, [objects]);
  return list;
}

/** Whether the object or group with this id is somewhere in the group. */
function holds(node: GroupNode, id: SceneId | null): boolean {
  return node.children.some((child) =>
    child.kind === 'object' ? child.object.id === id : child.group.id === id || holds(child, id),
  );
}

/** A click selects; with Shift or Ctrl these objects join the selection or leave it together. */
function select(
  session: CoreSession,
  touched: readonly ObjectId[],
  { shiftKey, ctrlKey }: MouseEvent,
) {
  attempt(() => {
    const before = session.objects().flatMap(({ id, selected }) => (selected ? [id] : []));
    const others = before.filter((id) => !touched.includes(id));
    const keepOthers = shiftKey || ctrlKey;
    const wereSelected = touched.every((id) => before.includes(id));
    const next = keepOthers ? others : [];
    if (!keepOthers || !wereSelected) next.push(...touched);
    session.execute({ name: 'selection.set', params: { objects: next } });
  });
}

interface ObjectRowProps {
  session: CoreSession;
  id: ObjectId;
  name: string;
  visible: boolean;
  selected: boolean;
  /** Name of the object that it is attached to. */
  leader: string | undefined;
  isPicture: boolean;
  /** Only a picture can be. */
  isLocked: boolean;
}

/**
 * While something is dragged the scene changes with every frame, but hardly ever a row. So a row
 * gets only what it shows, never the whole `ObjectInfo` or the list: those are new every time.
 */
const ObjectRow = memo(function ObjectRow(props: ObjectRowProps) {
  const { session, id, name, visible, selected, leader, isPicture, isLocked } = props;
  const { t } = useTranslation();
  const attached = leader === undefined ? '' : t('object.attachedTo', { name: leader });
  const Icon = isPicture ? Image : Box;

  return (
    <li className="flex items-center gap-0.5">
      <NameButton
        {...{ session, id, name, visible }}
        pressed={selected}
        tutorialId={`scene.object.${String(id)}`}
        renameCommand={(text) => ({ name: 'object.rename', params: { object: id, text } })}
        onSelect={(event) => {
          select(session, [id], event);
        }}
        icon={<Icon size={16} aria-hidden className="shrink-0 text-soft" />}
      >
        {isLocked && (
          <span
            role="img"
            aria-label={t('picture.isLocked')}
            title={t('picture.isLocked')}
            className="shrink-0 text-soft"
          >
            <Lock size={14} aria-hidden />
          </span>
        )}
        {attached && (
          <span role="img" aria-label={attached} title={attached} className="shrink-0 text-soft">
            <Link2 size={14} aria-hidden />
          </span>
        )}
      </NameButton>
      <EyeButton {...{ session, id, name, visible }} objects={[id]} />
    </li>
  );
});

interface GroupRowProps {
  session: CoreSession;
  node: GroupNode;
  isOpen: boolean;
  onToggle: () => void;
  children: ReactNode;
}

function GroupRow({ session, node, isOpen, onToggle, children }: GroupRowProps) {
  const { t } = useTranslation();
  const { group, members } = node;
  const { id } = group;
  const name = objectName(t, group.name);
  const seen = members.filter((member) => member.visible);
  const chosen = members.filter((member) => member.selected).length;
  const touched = seen.map((member) => member.id);
  return (
    <li>
      <div className="flex items-center gap-0.5">
        <button
          type="button"
          aria-expanded={isOpen}
          aria-label={t(isOpen ? 'object.closeGroup' : 'object.openGroup', { name })}
          data-tutorial-id={`scene.open.${String(id)}`}
          onClick={onToggle}
          className="grid h-8 w-5 shrink-0 place-items-center rounded-md text-soft hover:bg-raised hover:text-ink"
        >
          <ChevronDown
            size={14}
            aria-hidden
            className={`transition-transform ${isOpen ? '' : '-rotate-90'}`}
          />
        </button>
        <NameButton
          {...{ session, id, name }}
          visible={seen.length > 0}
          pressed={chosen > 0 && (chosen === seen.length || 'mixed')}
          tutorialId={`scene.group.${String(id)}`}
          renameCommand={(text) => ({ name: 'group.rename', params: { group: id, text } })}
          onSelect={(event) => {
            select(session, touched, event);
          }}
          icon={<Folder size={16} aria-hidden className="shrink-0 text-soft" />}
        >
          <span className="text-small text-soft">{members.length}</span>
        </NameButton>
        <EyeButton
          {...{ session, id, name }}
          visible={seen.length > 0}
          objects={members.map((member) => member.id)}
        />
      </div>
      {isOpen && <ul className="ml-4 flex flex-col gap-0.5 pt-0.5">{children}</ul>}
    </li>
  );
}

interface NameButtonProps {
  session: CoreSession;
  id: SceneId;
  name: string;
  visible: boolean;
  pressed: boolean | 'mixed';
  tutorialId: string;
  renameCommand: (text: string) => Command;
  onSelect: (event: MouseEvent) => void;
  icon: ReactNode;
  /** After the name. */
  children: ReactNode;
}

/** Turns into a field while the name is being typed. */
function NameButton(props: NameButtonProps) {
  const { session, id, name, visible, pressed, tutorialId, icon, children } = props;
  const { t } = useTranslation();
  const isRenaming = useUi((state) => state.renaming === id);
  const rename = useUi((state) => state.rename);
  if (isRenaming) {
    return (
      <TextField
        autoFocus
        label={t('object.name')}
        shown={name}
        onEnter={(text) => {
          session.execute(props.renameCommand(text));
        }}
        onDone={() => {
          rename(null);
        }}
        tutorialId="scene.rename"
        className="grow"
      />
    );
  }
  return (
    <button
      type="button"
      aria-pressed={pressed}
      data-tutorial-id={tutorialId}
      onClick={(event) => {
        props.onSelect(event);
      }}
      onDoubleClick={() => {
        rename(id);
      }}
      className={`list-row min-w-0 ${visible ? '' : 'text-soft italic'}`}
    >
      {icon}
      <span className="grow truncate">{name}</span>
      {children}
    </button>
  );
}

interface EyeButtonProps {
  session: CoreSession;
  id: SceneId;
  name: string;
  visible: boolean;
  /** What it hides or shows. */
  objects: ObjectId[];
}

function EyeButton({ session, id, name, visible, objects }: EyeButtonProps) {
  const { t } = useTranslation();
  const EyeIcon = visible ? Eye : EyeOff;
  return (
    <button
      type="button"
      aria-label={t(visible ? 'object.hide' : 'object.show', { name })}
      data-tutorial-id={`scene.visible.${String(id)}`}
      onClick={() => {
        attempt(() => {
          const params = { objects, visible: !visible };
          session.execute({ name: 'object.setVisible', params });
        });
      }}
      className="grid size-8 shrink-0 place-items-center rounded-md text-soft hover:bg-raised hover:text-ink"
    >
      <EyeIcon size={16} aria-hidden />
    </button>
  );
}
