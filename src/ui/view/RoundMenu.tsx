import { Content, Item, Portal, Root, Trigger } from '@radix-ui/react-dropdown-menu';
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type RefObject,
} from 'react';
import { useTranslation } from 'react-i18next';
import type { MenuPress, ScreenPoint } from '../../viewport';
import type { Level } from '../state/settings';
import { useUi } from '../state/store';
import { tools, visibleTools, type ToolContext, type ToolDefinition } from '../tools/registry';
import { runTool } from '../tools/runTool';
import { blenderName, toolText } from '../tools/toolText';
import { useEditState } from '../tools/useEditing';
import { useShortcutText } from '../tools/useShortcutText';
import {
  angleOf,
  directionOf,
  entriesOf,
  fitInside,
  neighbour,
  situationOf,
  type Direction,
  type Edges,
  type RoundMenuState,
  type Situation,
} from './menuDirections';

/** Between the menu and the edge of the window, in CSS pixels. */
const MARGIN = 8;
/** The sentence about an entry stands below the menu, or above it where there is no room. */
const CAPTION_WIDTH = 320;
const CAPTION_HEIGHT = 100;

interface RoundMenuProps {
  context: ToolContext;
}

/** What can be done with whatever lies under the pointer; opened with the right button. */
export function RoundMenu({ context }: RoundMenuProps) {
  const { t } = useTranslation();
  const menu = useUi((state) => state.roundMenu);
  const showRoundMenu = useUi((state) => state.showRoundMenu);
  /** Lies in the corner of the 3D view, so that everything in the menu is placed as on the view. */
  const corner = useRef<HTMLSpanElement>(null);
  const { viewport } = context;
  useEffect(
    () =>
      viewport.subscribeMenuPress((press) => {
        if (corner.current) follow(press, context, corner.current);
      }),
    [viewport, context],
  );
  return (
    // Not modal: an entry such as "rename" moves the focus into a field, and must be allowed to.
    <Root
      modal={false}
      open={menu !== null}
      onOpenChange={(isOpen) => {
        if (!isOpen) showRoundMenu(null);
      }}
    >
      <Trigger asChild>
        <span ref={corner} aria-hidden className="pointer-events-none absolute top-0 left-0" />
      </Trigger>
      <Portal>
        <Content
          align="start"
          avoidCollisions={false}
          aria-label={t('tool.roundMenu.name')}
          aria-labelledby={undefined}
          aria-orientation={undefined}
          data-tutorial-id="roundMenu"
          onKeyDownCapture={moveWithArrows}
          onCloseAutoFocus={(event) => {
            event.preventDefault(); // `Entries` gives the focus back.
          }}
          className="z-50"
        >
          {menu && <Entries {...{ menu, context, corner }} />}
        </Content>
      </Portal>
    </Root>
  );
}

const entrySelector = '[data-direction]';
const entryAt = (menu: Element, direction: Direction) =>
  menu.querySelector<HTMLElement>(`[data-direction="${direction}"]`);
const directionIn = (element: Element | null | undefined) =>
  (element?.closest<HTMLElement>(entrySelector)?.dataset.direction ?? null) as Direction | null;

/** Of all entries, only those that the level shows. */
function shownEntries(situation: Situation, level: Level) {
  const isEditing = situation !== 'space' && situation !== 'object';
  return entriesOf(situation, visibleTools(tools, level, isEditing));
}

/**
 * What the right button does. A click opens the menu, which then stays. Whoever knows the
 * direction of an entry holds the button down, moves that way and lets go, before the menu even
 * comes up; only in advanced mode, because a hand that slips must not surprise a beginner.
 */
function follow({ kind, start, point }: MenuPress, context: ToolContext, corner: Element) {
  const { settings, roundMenu: shown, showRoundMenu } = useUi.getState();
  const { level } = settings;
  if (kind === 'cancelled') {
    showRoundMenu(null);
    return;
  }
  const direction = directionOf({ x: point.x - start.x, y: point.y - start.y });
  if (level === 'basic') {
    if (kind === 'released' && !direction) showRoundMenu(menuAt(start, context));
    return;
  }

  const menu = shown ?? menuAt(start, context);
  // What is seen can be pointed at; as long as it is not, only the direction counts.
  let aimed = direction && ((shown && entryUnder(point, corner)) ?? direction);
  // Never anything else than what stands out at that moment.
  if (shown && kind === 'released') aimed = shown.aimed;
  const tool = shownEntries(menu.situation, level).find((it) => it.direction === aimed)?.tool;
  if (kind === 'released' && tool) {
    showRoundMenu(null);
    runTool(tool, context);
  } else {
    showRoundMenu({ ...menu, aimed: kind === 'held' && tool ? aimed : null });
  }
}

/** Selects what is there first: the menu is about it. */
function menuAt(at: ScreenPoint, { session, viewport }: ToolContext): RoundMenuState {
  return { at, situation: situationOf(session, viewport.takeAt(at)), aimed: null };
}

function entryUnder({ x, y }: ScreenPoint, corner: Element) {
  const { left, top } = corner.getBoundingClientRect();
  return directionIn(document.elementFromPoint(left + x, top + y));
}

/** Before Radix, for which a menu is a list and goes from top to bottom. */
function moveWithArrows(event: KeyboardEvent<HTMLElement>) {
  const menu = event.currentTarget;
  const from = directionIn(document.activeElement);
  const next = neighbour(from, event.key, (direction) => entryAt(menu, direction) !== null);
  if (event.key.startsWith('Arrow')) event.preventDefault();
  if (next) entryAt(menu, next)?.focus();
}

interface EntriesProps {
  menu: RoundMenuState;
  context: ToolContext;
  corner: RefObject<Element | null>;
}

interface Place {
  middle: ScreenPoint;
  /** Where the sentence about the entry stands. */
  caption: { top: number } | { bottom: number };
}

function Entries({ menu: { at, situation, aimed }, context, corner }: EntriesProps) {
  const { t } = useTranslation();
  const level = useUi((state) => state.settings.level);
  const middle = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<Place | null>(null);
  const [pointed, setPointed] = useState<Direction | null>(null);
  const entries = shownEntries(situation, level);

  useLayoutEffect(() => {
    if (middle.current && corner.current) setPlace(placeIn(corner.current, middle.current, at));
  }, [at, corner]);

  // The focus is the highlight, for the hand as for the keyboard and for screen readers.
  useEffect(() => {
    const menu = middle.current?.closest<HTMLElement>('[role="menu"]');
    if (!menu) return;
    if (aimed) entryAt(menu, aimed)?.focus();
    else if (directionIn(document.activeElement)) menu.focus();
  }, [aimed]);

  // Whoever came with the keyboard goes on where they were, unless the tool wanted the focus.
  const [before] = useState(() => document.activeElement);
  useEffect(
    () => () => {
      if (document.activeElement === document.body) (before as HTMLElement | null)?.focus();
    },
    [before],
  );

  const chosen = entries.find(({ direction }) => direction === pointed)?.tool;
  return (
    <div
      ref={middle}
      className="round-menu"
      style={{ left: place?.middle.x ?? 0, top: place?.middle.y ?? 0 }}
    >
      <span aria-hidden className="round-ring">
        {pointed && <span style={{ rotate: `${String(angleOf(pointed))}deg` }} />}
      </span>
      {entries.map(({ direction, tool }) => (
        <Entry key={direction} {...{ direction, tool, context, setPointed }} />
      ))}
      {place && (chosen || level === 'advanced') && (
        <p key={chosen?.id} aria-hidden className="round-caption appear-late" style={place.caption}>
          {chosen ? <About tool={chosen} level={level} /> : t('roundMenu.stroke')}
        </p>
      )}
    </div>
  );
}

interface EntryProps {
  direction: Direction;
  tool: ToolDefinition;
  context: ToolContext;
  setPointed: (direction: Direction | null) => void;
}

function Entry({ direction, tool, context, setPointed }: EntryProps) {
  const { t } = useTranslation();
  const edited = useEditState(context.session);
  const isOn = useUi((state) => tool.isOn?.(state, edited));
  const shortcut = useShortcutText(tool);
  return (
    <Item
      data-direction={direction}
      data-tutorial-id={`roundMenu.${tool.id}`}
      data-on={isOn}
      aria-description={toolText(t, tool, 'description')}
      onSelect={() => {
        runTool(tool, context);
      }}
      onFocus={() => {
        setPointed(direction);
      }}
      onBlur={() => {
        setPointed(null);
      }}
      className="round-entry"
    >
      <tool.icon size={18} aria-hidden />
      {toolText(t, tool, 'name')}
      {shortcut && <span className="pl-2 text-small text-soft">{shortcut}</span>}
    </Item>
  );
}

/** What the hint of its button says as well. */
function About({ tool, level }: { tool: ToolDefinition; level: Level }) {
  const { t } = useTranslation();
  const name = toolText(t, tool, 'name');
  const blender = level === 'advanced' ? blenderName(t, tool) : '';
  return (
    <>
      <span className="block font-semibold text-ink">
        {blender && blender !== name ? `${name} (${blender})` : name}
      </span>
      {toolText(t, tool, 'description')}
    </>
  );
}

/** Measured, because the names are of very different length in every language. */
function placeIn(corner: Element, menu: Element, at: ScreenPoint | null): Place {
  const view = corner.parentElement?.getBoundingClientRect() ?? new DOMRect();
  const middle = menu.getBoundingClientRect();
  const boxes = Array.from(menu.querySelectorAll(entrySelector), (it) =>
    it.getBoundingClientRect(),
  );
  const reach: Edges = {
    left: Math.min(-CAPTION_WIDTH / 2, ...boxes.map(({ left }) => left - middle.left)),
    top: Math.min(0, ...boxes.map(({ top }) => top - middle.top)),
    right: Math.max(CAPTION_WIDTH / 2, ...boxes.map(({ right }) => right - middle.left)),
    bottom: Math.max(0, ...boxes.map(({ bottom }) => bottom - middle.top)),
  };
  const room: Edges = {
    left: MARGIN - view.left,
    top: MARGIN - view.top,
    right: innerWidth - MARGIN - view.left,
    bottom: innerHeight - MARGIN - view.top,
  };
  const place = fitInside(at ?? { x: view.width / 2, y: view.height / 2 }, reach, room);
  const isRoomBelow = place.y + reach.bottom + CAPTION_HEIGHT <= room.bottom;
  return {
    middle: place,
    caption: isRoomBelow ? { top: reach.bottom + MARGIN } : { bottom: MARGIN - reach.top },
  };
}
