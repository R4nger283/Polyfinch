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
}

/** Two choices in one button: both words stay visible, a press anywhere swaps them. */
export function ChoiceSwitch(props: ChoiceSwitchProps) {
  const { off, on, checked } = props;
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
          {off.label}
        </span>
        <span className="segment" data-chosen={checked}>
          {on.icon}
          {on.label}
        </span>
      </button>
    </Hint>
  );
}
