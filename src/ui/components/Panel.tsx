import { ChevronDown } from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import type { TextKey } from '../i18n';
import { useUi, type PanelId } from '../state/store';

interface PanelProps {
  id: PanelId;
  nameKey: TextKey;
  blenderKey: TextKey;
  icon: ReactNode;
  children: ReactNode;
}

/** Panels open and close but never move, so people always find them in the same place. */
export function Panel({ id, nameKey, blenderKey, icon, children }: PanelProps) {
  const { t } = useTranslation();
  const open = useUi((state) => !state.closedPanels.includes(id));
  const togglePanel = useUi((state) => state.togglePanel);
  const advanced = useUi((state) => state.settings.level === 'advanced');
  const name = t(nameKey);
  const blenderName = t(blenderKey);
  return (
    <section data-tutorial-id={`panel.${id}`} className="rounded-xl bg-panel">
      <h2>
        <button
          type="button"
          aria-expanded={open}
          aria-controls={`panel-${id}`}
          onClick={() => {
            togglePanel(id);
          }}
          className="flex min-h-10 w-full items-center gap-2 rounded-xl px-3 py-1.5 text-left text-body font-semibold hover:bg-raised"
        >
          <span className="text-soft">{icon}</span>
          <span className="grow">
            {name}
            {advanced && blenderName !== name && (
              <span className="font-normal text-soft"> ({blenderName})</span>
            )}
          </span>
          <ChevronDown
            size={16}
            aria-hidden
            className={`shrink-0 text-soft transition-transform ${open ? '' : '-rotate-90'}`}
          />
        </button>
      </h2>
      <div id={`panel-${id}`} hidden={!open} className="px-3 pt-1 pb-3 text-body">
        {children}
      </div>
    </section>
  );
}
