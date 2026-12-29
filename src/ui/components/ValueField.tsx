import { Minus, Plus } from 'lucide-react';
import {
  createContext,
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
} from 'react';
import { useTranslation } from 'react-i18next';
import type { Quantity } from '../i18n/numbers';
import { useUi } from '../state/store';
import { attempt } from '../tools/runTool';

/**
 * What the fields inside are about, e.g. the number of an object. When that changes while someone
 * types, the text was meant for the last one and is not used for the new one.
 */
export const FieldsAbout = createContext<number | string | null>(null);

interface TextFieldProps {
  label: string;
  /** What the field shows while nobody is typing in it. */
  shown: string;
  /** Called with a text that differs from `shown`. May throw a `CoreError`. */
  onEnter: (text: string) => void;
  tutorialId: string;
  className?: string;
  /** Opens with the text selected, for a field that appears because somebody wants to type. */
  autoFocus?: boolean;
  /** After Enter, Esc or leaving the field. */
  onDone?: () => void;
  /** Up and down arrows. */
  onStep?: (direction: 1 | -1) => void;
}

/** Enter or leaving the field takes the text over, Esc brings the old one back. */
export function TextField(props: TextFieldProps) {
  const { label, shown, onEnter, tutorialId, className = '', autoFocus, onDone, onStep } = props;
  const about = useContext(FieldsAbout);
  const [last, setLast] = useState<{ text: string; about: typeof about } | null>(null);
  const typed = last?.about === about ? last.text : null;
  const isShown = useRef(false);
  useLayoutEffect(() => {
    isShown.current = true;
    return () => {
      // Hidden or gone while someone types: what it was about may be gone too.
      isShown.current = false;
      setLast(null);
    };
  }, []);

  function finish(accept: boolean) {
    // An untouched text is not entered: the field may show fewer digits than the value has.
    if (accept && typed !== null && typed !== shown) {
      attempt(() => {
        onEnter(typed);
      });
    }
    setLast(null);
    onDone?.();
  }
  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === 'Enter') event.currentTarget.blur();
    else if (event.key === 'Escape') {
      // `blur` below must not enter the text that is being thrown away.
      setLast(null);
      event.currentTarget.value = shown;
      event.currentTarget.blur();
    } else if (onStep && (event.key === 'ArrowUp' || event.key === 'ArrowDown')) {
      event.preventDefault();
      setLast(null);
      onStep(event.key === 'ArrowUp' ? 1 : -1);
    }
  }
  return (
    <input
      type="text"
      aria-label={label}
      autoComplete="off"
      spellCheck={false}
      data-tutorial-id={tutorialId}
      value={typed ?? shown}
      autoFocus={autoFocus}
      onFocus={(event) => {
        event.currentTarget.select();
        // WebKit (Linux, macOS) no longer does it by itself once the text is selected.
        event.currentTarget.scrollIntoView({ block: 'nearest' });
      }}
      onChange={(event) => {
        setLast({ text: event.currentTarget.value, about });
      }}
      onBlur={(event) => {
        finish(isShown.current && event.currentTarget.value !== shown);
      }}
      onKeyDown={onKeyDown}
      className={`field ${className}`}
    />
  );
}

interface ValueFieldProps {
  label: string;
  value: number;
  quantity: Quantity;
  /** May throw a `CoreError`; the field then shows the old value again. */
  onChange: (value: number) => void;
  tutorialId: string;
  /** Shows the unit and the buttons for one step down and up. */
  steppers?: boolean;
}

export function ValueField(props: ValueFieldProps) {
  const { label, value, quantity, onChange, tutorialId, steppers = false } = props;
  const { t } = useTranslation();
  const step = (direction: 1 | -1) => {
    attempt(() => {
      onChange(quantity.nudge(value, direction));
    });
  };
  const number = quantity.format(value);
  const field = (
    <TextField
      label={label}
      shown={steppers ? withUnit(number, quantity.unit) : number}
      onEnter={(text) => {
        const next = quantity.parse(text);
        if (next === null) useUi.getState().notify({ kind: 'notANumber' });
        else onChange(next);
      }}
      onStep={step}
      tutorialId={tutorialId}
      className={steppers ? 'text-center' : ''}
    />
  );
  if (!steppers) return field;
  return (
    <span className="flex items-center rounded-lg border border-line bg-bench">
      {([-1, 1] as const).map((direction) => {
        const button = (
          <button
            key={direction}
            type="button"
            aria-label={t(direction < 0 ? 'field.less' : 'field.more', { name: label })}
            onClick={() => {
              step(direction);
            }}
            className="grid size-8 shrink-0 place-items-center rounded-lg text-soft hover:bg-raised hover:text-ink"
          >
            {direction < 0 ? <Minus size={14} aria-hidden /> : <Plus size={14} aria-hidden />}
          </button>
        );
        return direction < 0 ? [button, <span key="field">{field}</span>] : button;
      })}
    </span>
  );
}

/** "×" stands before the number, "°" right behind it, everything else after a space. */
function withUnit(number: string, unit: string): string {
  if (unit === '×') return `× ${number}`;
  return unit === '°' || unit === '' ? `${number}${unit}` : `${number} ${unit}`;
}
