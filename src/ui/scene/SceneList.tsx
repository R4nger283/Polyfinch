import {
  Box,
  ChevronDown,
  CircleDashed,
  Eye,
  EyeOff,
  Folder,
  Image,
  Link2,
  Lock,
  SquareDashed,
} from 'lucide-react';
import {
  memo,
  useEffect,
  useRef,
  useState,
  type FocusEvent,
  type MouseEvent,
  type ReactNode,
  type RefObject,
} from 'react';
import { useTranslation } from 'react-i18next';
import type { Command, CoreSession, GroupId, ObjectId, ObjectInfo, SceneId } from '../../session';
import { Select } from '../components/Select';
import { TextField } from '../components/ValueField';
import { matchesSearch } from '../i18n/search';
import { useUi } from '../state/store';
import { tools, visibleTools, type ToolContext } from '../tools/registry';
import { attempt } from '../tools/runTool';
import { ToolButton } from '../tools/ToolButton';
import { useEditing } from '../tools/useEditing';
import { objectName } from './objectName';
import { ALWAYS_ALL, countRows, findRow, numberRows, rowsNeeded, slotsOf, type Row } from './rows';
import { filterTree, type GroupNode, type SceneNode } from './tree';
import { useSeenRows } from './useSeenRows';

interface SceneListProps {
  session: CoreSession;
  context: ToolContext | null;
  /** From `useListedObjects`: a new array whenever the list looks different, and only then. */
  objects: readonly ObjectInfo[];
  tree: readonly SceneNode[];
}

const states = ['all', 'visible', 'hidden', 'selected'] as const;
type State = (typeof states)[number];

/** Every object by name, inside its groups, with an eye that hides it or shows it again. */
export const SceneList = memo(function SceneList(props: SceneListProps) {
  const { session, context, objects, tree } = props;
  const { t } = useTranslation();
  const level = useUi((state) => state.settings.level);
  const isEditing = useEditing(session) !== null;
  const renaming = useUi((state) => state.renaming);
  const [text, setText] = useState('');
  const [state, setState] = useState<State>('all');
  const [closed, setClosed] = useState<ReadonlySet<GroupId>>(new Set());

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
  // What was searched for must not stay hidden in a closed group.
  const isOpen = (node: GroupNode) =>
    isFiltered || holds(node, renaming) || !closed.has(node.group.id);
  const rows = numberRows(shown, isOpen);
  const total = countRows(rows);
  const list = useRef<HTMLUListElement>(null);
  const seen = useSeenRows(list, total);
  const fresh = useNewlySelected(list, objects, rows);
  const [focused, setFocused] = useState<SceneId | null>(null);
  const indexOf = (id: SceneId | null) =>
    id === null ? [] : (findRow(rows, (node) => idOf(node) === id)?.index ?? []);
  // Tab goes on to the neighbours of what has the focus, wherever the wheel has gone since.
  const besideFocus = [indexOf(focused)].flat().flatMap((index) => [index - 1, index, index + 1]);
  const isNeeded = rowsNeeded(
    total,
    seen,
    [...besideFocus, indexOf(renaming), indexOf(fresh)].flat(),
  );

  const show = (level: readonly Row[]): ReactNode =>
    slotsOf(level, isNeeded).map((slot) => {
      if ('room' in slot) return <Room key={`room ${String(slot.before)}`} rows={slot.room} />;
      const { node, children } = slot.row;
      // Whoever cannot see the list hears how long it really is.
      const place = total > ALWAYS_ALL ? { place: slot.place + 1, places: level.length } : {};
      return node.kind === 'object' ? (
        <ObjectRow
          key={node.object.id}
          {...place}
          session={session}
          id={node.object.id}
          name={objectName(t, node.object.name)}
          visible={node.object.visible}
          selected={node.object.selected}
          leader={nameOf(node.object.follows)}
          kind={kindOf(node.object)}
          isLocked={node.object.image?.look.locked ?? false}
        />
      ) : (
        <GroupRow
          key={node.group.id}
          {...{ session, node, ...place }}
          isOpen={isOpen(node)}
          onToggle={() => {
            toggle(node.group.id);
          }}
        >
          {show(children)}
        </GroupRow>
      );
    });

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
          <Select
            tutorialId="scene.filter"
            label={t('panel.scene.filter.label')}
            value={state}
            text={t(`panel.scene.filter.${state}`)}
            choices={() =>
              states.map((name) => ({ value: name, text: t(`panel.scene.filter.${name}`) }))
            }
            onChange={(value) => {
              setState(states.find((name) => name === value) ?? 'all');
            }}
            className="w-28 shrink-0"
          />
        </div>
      )}
      {shown.length === 0 && <p className="text-soft">{t('panel.scene.nothingFound')}</p>}
      <ul
        ref={list}
        onFocus={(event) => {
          setFocused(rowOf(event.target));
        }}
        onBlur={(event: FocusEvent) => {
          if (!event.currentTarget.contains(event.relatedTarget)) setFocused(null);
        }}
        className="-mx-1 flex max-h-[22vh] flex-col gap-0.5 overflow-y-auto"
      >
        {show(rows)}
      </ul>
      <div className="-mx-1 mt-1 flex flex-wrap justify-between border-t border-line pt-1">
        {visibleTools(tools, level, isEditing)
          .filter((tool) => tool.group === 'scene')
          .map((tool) => (
            <ToolButton
              key={tool.id}
              {...{ tool, context }}
              nameless
              iconSize={18}
              side="bottom"
              className="icon-button"
            />
          ))}
      </div>
    </>
  );
});

const idOf = (node: SceneNode): SceneId =>
  node.kind === 'object' ? node.object.id : node.group.id;

/** The object or group in whose row the element is. */
function rowOf(element: Element): SceneId | null {
  const id = element.closest<HTMLElement>('[data-row]')?.dataset['row'];
  return id === undefined ? null : Number(id);
}

/**
 * As high as so many rows, which nobody sees at the moment. With less motion every change is a
 * transition, though a short one (theme.css): the list would be too short for a moment, and jump.
 */
function Room({ rows }: { rows: number }) {
  const height = `calc(${String(rows)} * 2.125rem - 0.125rem)`;
  const className = 'shrink-0 transition-none';
  return <li aria-hidden role="presentation" className={className} style={{ height }} />;
}

/** What is selected of a group: all that can be seen of it, only a part, or nothing. */
function isPressed({ members }: GroupNode): boolean | 'mixed' {
  const seen = members.filter((member) => member.visible);
  const chosen = members.filter((member) => member.selected).length;
  return chosen > 0 && (chosen === seen.length || 'mixed');
}

/**
 * Something selected in the 3D view, or just added, may be further down in a long list: then it is
 * brought into view. Says which row that is, because it must be there for that.
 */
function useNewlySelected(
  list: RefObject<HTMLUListElement | null>,
  objects: readonly ObjectInfo[],
  rows: readonly Row[],
): SceneId | null {
  const selected = useRef<SceneId[]>([]);
  const before = useRef(new Set<SceneId>());
  const [fresh, setFresh] = useState<{ id: SceneId } | null>(null);
  useEffect(() => {
    const collect = (level: readonly Row[]): SceneId[] =>
      level.flatMap(({ node, children }) => {
        const own = node.kind === 'object' ? node.object.selected : isPressed(node) === true;
        return [...(own ? [idOf(node)] : []), ...collect(children)];
      });
    selected.current = collect(rows);
  });
  useEffect(() => {
    // The first of the new ones: of a whole group that is the group itself.
    const id = selected.current.find((id) => !before.current.has(id));
    before.current = new Set(selected.current);
    if (id !== undefined) setFresh({ id });
  }, [objects]);
  useEffect(() => {
    if (!fresh) return;
    const row = list.current?.querySelector(`[data-row="${String(fresh.id)}"] [aria-pressed]`);
    row?.scrollIntoView({ block: 'nearest' });
  }, [list, fresh]);
  return fresh?.id ?? null;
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

/** `partner`: at work in an effect of another object. */
const looks = { shape: Box, picture: Image, hole: CircleDashed, partner: SquareDashed } as const;
type Kind = keyof typeof looks;

function kindOf({ image, hole, role }: ObjectInfo): Kind {
  if (image) return 'picture';
  if (hole) return 'hole';
  return role === 'tool' ? 'partner' : 'shape';
}

interface ObjectRowProps {
  session: CoreSession;
  id: ObjectId;
  name: string;
  visible: boolean;
  selected: boolean;
  /** Name of the object that it is attached to. */
  leader: string | undefined;
  kind: Kind;
  /** Only a picture can be. */
  isLocked: boolean;
  /** Which one it is of how many, if not all of them are elements of the page. */
  place?: number;
  places?: number;
}

/**
 * While something is dragged the scene changes with every frame, but hardly ever a row. So a row
 * gets only what it shows, never the whole `ObjectInfo` or the list: those are new every time.
 */
const ObjectRow = memo(function ObjectRow(props: ObjectRowProps) {
  const { session, id, name, visible, selected, leader, kind, isLocked } = props;
  const { t } = useTranslation();
  const attached = leader === undefined ? '' : t('object.attachedTo', { name: leader });
  const Icon = looks[kind];
  const isTool = kind === 'hole' || kind === 'partner';
  // What it looks like in the 3D view needs a word here.
  const role = isTool ? { role: 'img', 'aria-label': t(`object.is.${kind}`) } : {};

  return (
    <li
      data-row={id}
      aria-posinset={props.place}
      aria-setsize={props.places}
      className="flex items-center gap-0.5"
    >
      <NameButton
        {...{ session, id, name, visible }}
        pressed={selected}
        tutorialId={`scene.object.${String(id)}`}
        renameCommand={(text) => ({ name: 'object.rename', params: { object: id, text } })}
        onSelect={(event) => {
          select(session, [id], event);
        }}
        icon={
          <span
            {...role}
            title={isTool ? t(`object.is.${kind}`) : undefined}
            className="shrink-0 text-soft"
          >
            <Icon size={16} aria-hidden />
          </span>
        }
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
  place?: number;
  places?: number;
  children: ReactNode;
}

function GroupRow(props: GroupRowProps) {
  const { session, node, isOpen, onToggle, children } = props;
  const { t } = useTranslation();
  const { group, members } = node;
  const { id } = group;
  const name = objectName(t, group.name);
  const seen = members.filter((member) => member.visible);
  const touched = seen.map((member) => member.id);
  return (
    <li data-row={id} aria-posinset={props.place} aria-setsize={props.places}>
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
          pressed={isPressed(node)}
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
