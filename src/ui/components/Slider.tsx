import { useEffect, useRef, useState } from 'react';

interface Range {
  min: number;
  max: number;
  step: number;
}

interface SliderProps {
  label: string;
  value: number;
  /** The value with its unit, for screen readers. */
  text: string;
  range: Range;
  tutorialId: string;
  className?: string;
  /** Many times while it is dragged or an arrow key is held down. */
  onSlide: (value: number) => void;
  /** Let go; only after `onSlide`. */
  onSettle: () => void;
  /** Esc: as if it had not been touched. Only after `onSlide`. */
  onCancel: () => void;
}

/** One movement is one step: from the first change until the mouse button or the key goes up. */
export function Slider(props: SliderProps) {
  const { label, value, text, tutorialId, className = '', onSlide } = props;
  const input = useRef<HTMLInputElement>(null);
  /** Stays the same during a movement, or the handle would run away from the pointer. */
  const [held, setHeld] = useState<Range | null>(null);
  const { min, max, step } = held ?? props.range;
  const state = useRef({ isSliding: false, isGivenUp: false });

  const end = (finish: () => void) => {
    if (!state.current.isSliding) return;
    state.current.isSliding = false;
    setHeld(null);
    finish();
  };
  const settle = () => {
    state.current.isGivenUp = false;
    end(props.onSettle);
  };
  const latest = useRef(settle);
  useEffect(() => {
    latest.current = settle;
  });
  useEffect(() => {
    const element = input.current;
    const finish = () => {
      latest.current();
    };
    // Tools of the browser set a value without touching the mouse or a key; React has no event
    // of its own for this one.
    element?.addEventListener('change', finish);
    return () => {
      element?.removeEventListener('change', finish);
      finish();
    };
  }, []);

  return (
    <input
      ref={input}
      type="range"
      aria-label={label}
      aria-valuetext={text}
      data-tutorial-id={tutorialId}
      {...{ min, max, step, value }}
      onChange={(event) => {
        // After Esc the button is still down.
        if (state.current.isGivenUp) return;
        if (!state.current.isSliding) setHeld(props.range);
        state.current.isSliding = true;
        onSlide(event.currentTarget.valueAsNumber);
      }}
      onPointerUp={settle}
      onPointerCancel={settle}
      onKeyUp={(event) => {
        // The button may still be down after Esc.
        if (event.key !== 'Escape') settle();
      }}
      onBlur={settle}
      onKeyDown={(event) => {
        if (event.key !== 'Escape' || !state.current.isSliding) return;
        // It means this movement and nothing else that Esc ends.
        event.stopPropagation();
        state.current.isGivenUp = true;
        end(props.onCancel);
      }}
      className={`slider ${className}`}
    />
  );
}
