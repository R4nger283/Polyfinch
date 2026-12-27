import { Content, Portal, Root, Trigger } from '@radix-ui/react-tooltip';
import { GraduationCap } from 'lucide-react';
import { useRef, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { useLessons } from '../useLessons';

interface HintProps {
  title: string;
  description?: string;
  /** Extra line for "why not" or "how to". */
  note?: string;
  shortcut?: string;
  side?: 'top' | 'right' | 'bottom' | 'left';
  /** Values of `data-tutorial-id`: if a lesson teaches one of them, the hint leads there. */
  taught?: readonly string[];
  /** Shows nothing, for a button whose own window is open. */
  isQuiet?: boolean;
  /** One element that can hold a ref; Radix attaches its handlers to it. */
  children: ReactNode;
}

/**
 * Shown on hover and on keyboard focus: what it is, one sentence about it, its shortcut, and the
 * way to its lesson.
 */
export function Hint(props: HintProps) {
  const { title, description, note, shortcut, side = 'bottom', taught = [] } = props;
  const { isQuiet = false, children } = props;
  const { t } = useTranslation();
  const [isOpen, setOpen] = useState(false);
  const element = useRef<HTMLButtonElement>(null);
  const lesson = useLessons().about(taught);
  const words = [title, shortcut, description, note, lesson?.title];
  return (
    <Root
      open={isOpen && !isQuiet}
      onOpenChange={(open) => {
        // Not where a click somewhere else has put the focus: nobody asked about it, and it would
        // cover what is beside it.
        setOpen(open && element.current?.matches(':hover, :focus-visible') !== false);
      }}
    >
      <Trigger ref={element} asChild>
        {children}
      </Trigger>
      <Portal>
        <Content
          side={side}
          sideOffset={8}
          collisionPadding={8}
          // Radix repeats everything out of sight for screen readers; a button must not be there twice.
          aria-label={lesson ? words.filter(Boolean).join('. ') : undefined}
          className="z-50 max-w-72 rounded-lg border border-line bg-raised px-3 py-2 text-small text-ink shadow-lg"
        >
          <span className="flex items-baseline justify-between gap-4 font-semibold">
            {title}
            {shortcut && <kbd className="key">{shortcut}</kbd>}
          </span>
          {description && <span className="mt-0.5 block text-soft">{description}</span>}
          {note && <span className="mt-1.5 block font-medium">{note}</span>}
          {lesson && (
            <button
              type="button"
              data-tutorial-id="hint.lesson"
              onClick={() => {
                setOpen(false);
                lesson.open();
              }}
              className="-mx-1 mt-1.5 flex min-h-8 w-[calc(100%+0.5rem)] items-center gap-2 rounded-md border-t border-line px-1 text-left hover:bg-panel"
            >
              <GraduationCap size={16} aria-hidden className="shrink-0 text-accent" />
              <span className="shrink-0 font-semibold">{t('tutorial.open')}</span>
              <span className="truncate text-soft">{lesson.title}</span>
            </button>
          )}
        </Content>
      </Portal>
    </Root>
  );
}
