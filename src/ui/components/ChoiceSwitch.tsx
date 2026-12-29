import type { ReactNode } from 'react';
import { Hint } from './Hint';

interface Choice {
  label: string;
  icon?: ReactNode;
}

interface ChoiceSwitchProps {
  tutorialId: string;
  /** Names the state that `on` stands for, e.g. "Advanced mode". */
  label: string;
  description: string;
  off: Choice;
  on: Choice;
  checked: boolean;
  onChange: (checked: boolean) => void;
  hintSide?: 'top' | 'bottom';
  /** The pictures say enough; the words are in the hint. */
  iconsOnly?: boolean;
}

/** Two choices in one button: both stay visible, a press anywhere swaps them. */
export function ChoiceSwitch(props: ChoiceSwitchProps) {
  const { off, on, checked, iconsOnly } = props;
  return (
    <Hint title={props.label} description={props.description} side={props.hintSide}>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={props.label}
        data-tutorial-id={props.tutorialId}
        onClick={() => {
          props.onChange(!checked);
        }}
        className="segments"
      >
        <span className="segment" data-chosen={!checked}>
          {off.icon}
          {!iconsOnly && off.label}
        </span>
        <span className="segment" data-chosen={checked}>
          {on.icon}
          {!iconsOnly && on.label}
        </span>
      </button>
    </Hint>
  );
}
