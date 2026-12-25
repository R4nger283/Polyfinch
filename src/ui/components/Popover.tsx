import { Content, Root, Title, Trigger } from '@radix-ui/react-dialog';
import { ChevronDown } from 'lucide-react';
import { useRef, type ReactNode } from 'react';
import { useUi, type PopoverId } from '../state/store';
import { Hint } from './Hint';

interface PopoverProps {
  id: PopoverId;
  title: string;
  /** Which edge it shares with the element around it, which has to be `relative`. */
  align: 'left' | 'right';
  /** What the button shows, before the arrow that all of them have. */
  button: ReactNode;
  /** `data-tutorial-id` of the button. */
  buttonId: string;
  /** For the hint of the button. */
  name: string;
  description: string;
  shortcut?: string;
  children: ReactNode;
}

/**
 * A button and the small window that opens below it. What is behind it can still be seen and used:
 * it closes with Esc and with a click beside it. Tab goes around inside of it.
 */
export function Popover(props: PopoverProps) {
  const { id, title, align, button, buttonId, name, description, shortcut, children } = props;
  const isOpen = useUi((state) => state.popover === id);
  const openPopover = useUi((state) => state.openPopover);
  /** Where the keyboard was. After a click the focus must not stay on the button (`start.tsx`). */
  const cameFrom = useRef<Element | null>(null);
  return (
    <Root
      modal={false}
      open={isOpen}
      onOpenChange={(open) => {
        openPopover(open ? id : null);
      }}
    >
      <Hint title={name} description={description} shortcut={shortcut} isQuiet={isOpen}>
        <Trigger data-tutorial-id={buttonId} aria-label={title} className="overlay-button">
          {button}
          <ChevronDown size={14} aria-hidden />
        </Trigger>
      </Hint>
      <Content
        data-tutorial-id={`popover.${id}`}
        data-popover
        aria-describedby={undefined}
        onOpenAutoFocus={(event) => {
          event.preventDefault();
          const { activeElement } = document;
          cameFrom.current = activeElement?.matches(':focus-visible') ? activeElement : null;
          (event.currentTarget as HTMLElement).focus();
        }}
        onInteractOutside={() => {
          cameFrom.current = null;
        }}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (cameFrom.current instanceof HTMLElement) cameFrom.current.focus();
        }}
        className={`popover ${align === 'left' ? 'left-0' : 'right-0'}`}
      >
        <Title className="font-semibold">{title}</Title>
        {children}
      </Content>
    </Root>
  );
}

interface OptionProps {
  tutorialId: string;
  name: string;
  /** One sentence below the name. */
  note: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}

/** Something that is on or off. */
export function Option({ tutorialId, name, note, checked, onChange }: OptionProps) {
  return (
    <label className="flex cursor-pointer gap-2.5 rounded-lg px-2 py-1.5 hover:bg-raised">
      <input
        type="checkbox"
        checked={checked}
        data-tutorial-id={tutorialId}
        onChange={({ target }) => {
          onChange(target.checked);
        }}
        className="mt-0.5 size-4 shrink-0 cursor-pointer accent-accent"
      />
      <span>
        <span className="block font-medium">{name}</span>
        <span className="block text-small text-soft">{note}</span>
      </span>
    </label>
  );
}
