import {
  Content,
  Portal,
  RadioGroup,
  RadioItem,
  Root,
  Trigger,
} from '@radix-ui/react-dropdown-menu';
import { Check } from 'lucide-react';
import { useRef } from 'react';

interface SelectProps {
  /** `data-tutorial-id` of the button; that of every choice is this and the value. */
  tutorialId: string;
  /** What it is about; nobody sees it here. */
  label: string;
  value: string;
  /** What is chosen now. */
  text: string;
  /** Asked for only while the list is open: there may be hundreds. */
  choices: () => readonly { value: string; text: string }[];
  onChange: (value: string) => void;
  className?: string;
}

/**
 * One of many in a list that opens. It is no `<select>`, whose list the system draws: on Linux that
 * one is white in the dark theme too, and does not stay inside the screen.
 */
export function Select(props: SelectProps) {
  const { tutorialId, label, value, text, choices, onChange, className = '' } = props;
  const isByKeyboard = useRef(false);
  return (
    <Root modal={false}>
      <Trigger
        data-tutorial-id={tutorialId}
        data-value={value}
        aria-label={`${label}: ${text}`}
        onPointerDown={() => {
          isByKeyboard.current = false;
        }}
        onKeyDown={() => {
          isByKeyboard.current = true;
        }}
        className={`field select ${className}`}
      >
        {text}
      </Trigger>
      <Portal>
        <Content
          align="end"
          sideOffset={2}
          collisionPadding={8}
          onCloseAutoFocus={(event) => {
            // After a click the next key is meant for the 3D view.
            if (!isByKeyboard.current) event.preventDefault();
          }}
          className="menu max-w-80 min-w-(--radix-dropdown-menu-trigger-width)"
        >
          <Choices {...{ tutorialId, value, choices, onChange }} />
        </Content>
      </Portal>
    </Root>
  );
}

/** Not there before the list opens. */
function Choices(props: Pick<SelectProps, 'tutorialId' | 'value' | 'choices' | 'onChange'>) {
  const { tutorialId, value: chosen, choices, onChange } = props;
  return (
    <RadioGroup value={chosen} onValueChange={onChange}>
      {choices().map(({ value, text }) => (
        <RadioItem
          key={value}
          value={value}
          data-tutorial-id={`${tutorialId}.${value}`}
          data-on={value === chosen}
          className="menu-item"
        >
          <span className="min-w-0 grow truncate">{text}</span>
          <Check
            size={16}
            aria-hidden
            className={`text-accent ${value === chosen ? '' : 'invisible'}`}
          />
        </RadioItem>
      ))}
    </RadioGroup>
  );
}
