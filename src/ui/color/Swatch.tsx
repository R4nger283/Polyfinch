import { useEffect, useRef, useState, type ReactNode } from 'react';
import type { Paint } from '../../session';
import { attachPull, type Pull } from '../../viewport';
import { Hint } from '../components/Hint';
import type { ToolContext } from '../tools/registry';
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
  /** What it gives to a thing that it is dropped on. */
  paint: Paint;
  /** Whether one has to see how it shines to know what it is. */
  isMaterial?: boolean;
  /** A click. */
  onPress: () => void;
  /** The mouse or the keyboard is on it now, or has left it. */
  onPoint?: (isPointedAt: boolean) => void;
  children: ReactNode;
}

/**
 * What the mouse or the keyboard is on in a row of small round buttons. The heading above them
 * names it: a hint would take its time, and cover the ones beside it.
 */
export function usePointed(): [string | null, (name: string) => (isPointedAt: boolean) => void] {
  const [pointed, setPointed] = useState<string | null>(null);
  const follow = (name: string) => (isPointedAt: boolean) => {
    setPointed((last) => {
      if (isPointedAt) return name;
      return last === name ? null : last;
    });
  };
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
  const button = useRef<HTMLButtonElement>(null);
  const pull = useRef<Pull | null>(null);
  const latest = useRef(props);
  useEffect(() => {
    latest.current = props;
  });
  useEffect(() => {
    if (!button.current || !context) return;
    const attached = attachPull(button.current, () => {
      const { paint, isMaterial } = latest.current;
      const restore = isMaterial ? showMaterials() : () => undefined;
      const drag = context.viewport.bringPaint(paint);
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
    pull.current = attached;
    return () => {
      pull.current = null;
      attached.detach();
    };
  }, [context]);
  const it = (
    <button
      ref={button}
      type="button"
      aria-label={name}
      aria-pressed={isOn}
      data-tutorial-id={tutorialId}
      onClick={({ detail }) => {
        // Without `detail` it comes from the keyboard, which cannot pull anything.
        if (detail > 0 && pull.current?.wasPulled()) return;
        props.onPress();
      }}
      onPointerEnter={() => props.onPoint?.(true)}
      onPointerLeave={() => props.onPoint?.(false)}
      onFocus={() => props.onPoint?.(true)}
      onBlur={() => props.onPoint?.(false)}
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
