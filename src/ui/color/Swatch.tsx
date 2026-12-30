import { memo, useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import type { Paint } from '../../session';
import { attachPull, type CarryOut, type Pull } from '../../viewport';
import { Hint } from '../components/Hint';
import { showProblem } from '../errors/showProblem';
import { withJob } from '../jobs/withJob';
import type { ToolContext } from '../tools/registry';
import { attempt } from '../tools/runTool';
import { bringSaved } from './bringSaved';
import type { ReadMaterial } from './savedMaterials';
import { showMaterials } from './showMaterials';

interface PaintButtonProps {
  name: string;
  /** Shows a hint with the name and this. Without it the heading has to say the name (`usePointed`). */
  help?: string;
  /** Where there is nothing that the hint must not cover. */
  helpSide?: 'top' | 'left';
  isOn: boolean;
  tutorialId: string;
  className: string;
  context: ToolContext | null;
  /** What it gives to a thing that it is dropped on, or how to read that from its file. */
  paint: Paint | (() => Promise<ReadMaterial | null>);
  /** Whether one has to see how it shines to know what it is. */
  isMaterial?: boolean;
  /** A click. */
  onPress: () => void;
  /** The mouse or the keyboard is on the one with this name now, or has left it. */
  onPoint?: (name: string, isPointedAt: boolean) => void;
  children: ReactNode;
}

/**
 * What the mouse or the keyboard is on in a row of small round buttons. The heading above them
 * names it: a hint would take its time, and cover the ones beside it.
 */
export function usePointed(): [string | null, (name: string, isPointedAt: boolean) => void] {
  const [pointed, setPointed] = useState<string | null>(null);
  const follow = useCallback((name: string, isPointedAt: boolean) => {
    setPointed((last) => {
      if (isPointedAt) return name;
      return last === name ? null : last;
    });
  }, []);
  return [pointed, follow];
}

/** Says it for the eye only; the buttons have their names themselves. */
export function PaintHeading({ title, named }: { title: string; named: string | null }) {
  return (
    <h4 aria-hidden className="flex justify-between gap-2 text-small text-soft">
      <span className="font-semibold">{title}</span>
      {named !== null && <span className="truncate">{named}</span>}
    </h4>
  );
}

/** Paints what is selected. Pulled into the 3D view, it paints what it is dropped on. */
export function PaintButton(props: PaintButtonProps) {
  const { name, help, helpSide = 'top', isOn, tutorialId, className, context, children } = props;
  const pull = useRef<Pull | null>(null);
  const latest = useRef(props);
  useEffect(() => {
    latest.current = props;
  });
  useEffect(
    () => () => {
      pull.current?.detach();
      pull.current = null;
    },
    [context],
  );
  /** Not before the mouse comes to it: there are dozens of these, and most are never pulled. */
  const prepare = (button: HTMLButtonElement) => {
    if (!context) return;
    pull.current ??= attachPull(button, () => {
      const { name: called, paint, isMaterial } = latest.current;
      const { session, viewport } = context;
      const restore = isMaterial ? showMaterials() : () => undefined;
      const carryOut = (...[command, rest]: Parameters<CarryOut>) =>
        withJob('layingOut', called, rest).then(
          () => {
            attempt(() => {
              session.execute(command);
            });
          },
          (error: unknown) => {
            restore();
            showProblem(error);
          },
        );
      const drag =
        typeof paint === 'function'
          ? bringSaved({ viewport, session, reading: paint(), carryOut })
          : viewport.bringPaint(paint, (...values) => void carryOut(...values));
      return {
        ...drag,
        finish(modifiers) {
          const isThere = drag.stands();
          drag.finish(modifiers);
          if (!isThere) restore();
        },
        cancel() {
          drag.cancel();
          restore();
        },
      };
    });
  };
  const it = (
    <button
      type="button"
      aria-label={name}
      aria-pressed={isOn}
      data-tutorial-id={tutorialId}
      onClick={({ detail }) => {
        // Without `detail` it comes from the keyboard, which cannot pull anything.
        if (detail > 0 && pull.current?.wasPulled()) return;
        props.onPress();
      }}
      onPointerEnter={({ currentTarget }) => {
        prepare(currentTarget);
        props.onPoint?.(name, true);
      }}
      onPointerLeave={() => props.onPoint?.(name, false)}
      onFocus={() => props.onPoint?.(name, true)}
      onBlur={() => props.onPoint?.(name, false)}
      className={className}
    >
      {children}
    </button>
  );
  if (help === undefined) return it;
  return (
    <Hint title={name} description={help} side={helpSide}>
      {it}
    </Hint>
  );
}

/** Something that is always there to paint with. */
export interface ReadyPaint {
  id: string;
  name: string;
  help?: string;
  tutorialId: string;
  paint: Paint;
  /** Its colour, null for none, or a small picture of it. */
  sample: { color: string | null } | { picture: string | undefined };
}

interface ReadyPaintsProps {
  label: string;
  /** The same list as long as the words are the same. */
  paints: readonly ReadyPaint[];
  /** Which one the selected things have. */
  chosen: string | null;
  context: ToolContext | null;
  isMaterial?: boolean;
  /** The same functions every time (`useSteady`). */
  onPress: (id: string) => void;
  onPoint: (name: string, isPointedAt: boolean) => void;
}

/**
 * Small round buttons side by side. There are so many that drawing all of them again would delay
 * every selection: only those are drawn that become the chosen one, or are it no longer.
 */
export const ReadyPaints = memo(function ReadyPaints(props: ReadyPaintsProps) {
  const { label, paints, chosen, ...rest } = props;
  return (
    <div role="group" aria-label={label} className="grid grid-cols-8">
      {paints.map((paint) => (
        <ReadyButton key={paint.id} {...{ paint }} isOn={paint.id === chosen} {...rest} />
      ))}
    </div>
  );
});

type ReadyButtonProps = Omit<ReadyPaintsProps, 'label' | 'paints' | 'chosen'> & {
  paint: ReadyPaint;
  isOn: boolean;
};

const ReadyButton = memo(function ReadyButton({ paint, onPress, ...rest }: ReadyButtonProps) {
  const { id, sample, ...about } = paint;
  return (
    <PaintButton
      {...about}
      {...rest}
      onPress={() => {
        onPress(id);
      }}
      className="swatch"
    >
      {'color' in sample ? (
        <ColorDot color={sample.color} />
      ) : (
        <img src={sample.picture} alt="" draggable={false} />
      )}
    </PaintButton>
  );
});

/** The newest version of something to do, as a function that stays the same. Not while drawing. */
export function useSteady<Values extends unknown[]>(run: (...values: Values) => void) {
  const latest = useRef(run);
  useEffect(() => {
    latest.current = run;
  });
  return useCallback((...values: Values) => {
    latest.current(...values);
  }, []);
}

/** Null for none. */
export function ColorDot({ color }: { color: string | null }) {
  return (
    <span
      aria-hidden
      className={color === null ? 'color-dot color-dot-plain' : 'color-dot'}
      style={color === null ? undefined : { backgroundColor: color }}
    />
  );
}
