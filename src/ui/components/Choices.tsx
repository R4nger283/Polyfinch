import { useId } from 'react';

interface ChoicesProps<T extends string> {
  /** `data-tutorial-id` of every choice is this and the value. */
  tutorialId: string;
  label: string;
  note?: string;
  value: T;
  /** `idle` ones look quiet but still answer, so that somebody can say why they do nothing. */
  choices: readonly { value: T; text: string; idle?: boolean }[];
  onChange: (value: T) => void;
}

type SegmentsProps<T extends string> = Pick<
  ChoicesProps<T>,
  'tutorialId' | 'value' | 'choices' | 'onChange'
>;

/** Only the choices; what they are about has to stand beside them, in a `radiogroup`. */
export function Segments<T extends string>(props: SegmentsProps<T>) {
  const { tutorialId, value: current, choices } = props;
  const name = useId();
  return (
    <div className="segments">
      {choices.map(({ value, text, idle }) => (
        <label
          key={value}
          className="segment cursor-pointer"
          data-chosen={value === current}
          data-idle={idle}
        >
          <input
            type="radio"
            name={name}
            checked={value === current}
            aria-disabled={idle}
            data-tutorial-id={`${tutorialId}.${value}`}
            onChange={() => {
              props.onChange(value);
            }}
            className="sr-only"
          />
          {text}
        </label>
      ))}
    </div>
  );
}

/** One of a few, all of them visible. */
export function Choices<T extends string>(props: ChoicesProps<T>) {
  const { label, note } = props;
  const id = useId();
  return (
    <div
      role="radiogroup"
      aria-labelledby={id}
      className="flex flex-wrap items-center gap-x-6 py-3"
    >
      <span id={id} className="grow font-medium">
        {label}
      </span>
      <Segments {...props} />
      {note && <p className="mt-1.5 basis-full text-small text-soft">{note}</p>}
    </div>
  );
}
