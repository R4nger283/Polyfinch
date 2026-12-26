import { Close, Content, Description, Overlay, Portal, Root, Title } from '@radix-ui/react-dialog';
import { X } from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

interface DialogProps {
  tutorialId: string;
  title: string;
  /** One sentence below the title. */
  description?: string;
  onClose: () => void;
  /** Esc closes; return false to keep the dialog open, e.g. because Esc ends something inside. */
  onEscape?: () => boolean;
  wide?: boolean;
  /** For choices that change its height: what was clicked stays under the pointer. */
  steady?: boolean;
  /** Stands at the side, so that the model stays visible while its choices are changed. */
  aside?: boolean;
  /** Blocks everything at once but shows itself only after a moment: it may be over by then. */
  late?: boolean;
  children: ReactNode;
  /** Buttons at the lower right. */
  actions?: ReactNode;
}

/** A window in front of the program. It keeps the focus until it is closed. */
export function Dialog(props: DialogProps) {
  const { tutorialId, title, description, onClose, onEscape, children, actions } = props;
  const { wide, steady, aside, late } = props;
  const lateness = late ? 'appear-late' : '';
  const { t } = useTranslation();
  return (
    <Root
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <Portal>
        <Overlay className={`${aside ? 'fixed inset-0 z-40' : 'dialog-shade'} ${lateness}`} />
        <Content
          data-tutorial-id={tutorialId}
          // Radix warns when a dialog has no description; null says that this is on purpose.
          {...(description ? {} : { 'aria-describedby': undefined })}
          onEscapeKeyDown={(event) => {
            if (onEscape && !onEscape()) event.preventDefault();
          }}
          onOpenAutoFocus={(event) => {
            // Radix would take the first button, which is the one that closes the window.
            event.preventDefault();
            (event.currentTarget as HTMLElement).focus();
          }}
          onCloseAutoFocus={(event) => {
            // The key that opened it would press the button that has the focus.
            event.preventDefault();
          }}
          className={`dialog ${aside ? 'dialog-aside' : wide ? 'max-w-2xl' : 'max-w-lg'} ${steady ? 'dialog-steady' : ''} ${lateness}`}
        >
          <header className="flex items-start justify-between gap-4 px-5 pt-4 pb-3">
            <div>
              <Title className="text-mode font-semibold">{title}</Title>
              {description && <Description className="mt-0.5 text-soft">{description}</Description>}
            </div>
            <Close
              aria-label={t('dialog.close')}
              className="-mr-2 grid size-9 shrink-0 place-items-center rounded-lg text-soft hover:bg-raised hover:text-ink"
            >
              <X size={18} aria-hidden />
            </Close>
          </header>
          <div className="min-h-0 overflow-y-auto px-5 pt-1 pb-5">{children}</div>
          {actions && (
            <footer className="flex justify-end gap-2 border-t border-line px-5 py-3">
              {actions}
            </footer>
          )}
        </Content>
      </Portal>
    </Root>
  );
}
