import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import type { CoreSession } from '../../session';
import { translateDynamic } from '../i18n';
import { attempt } from '../tools/runTool';
import { useSessionValue } from './useSessionValue';

const readSteps = (session: CoreSession) => session.steps();

/** Every step, oldest first. Choosing one goes there, back or forth; nothing is lost by that. */
export function HistoryList({ session }: { session: CoreSession }) {
  const { t } = useTranslation();
  const { done, undone } = useSessionValue(session, readSteps);
  const now = useRef<HTMLLIElement>(null);
  useEffect(() => {
    now.current?.scrollIntoView({ block: 'nearest' });
  }, [done.length]);

  return (
    <ol className="-mx-1 flex max-h-[22vh] flex-col overflow-y-auto">
      {[null, ...done, ...undone].map((command, index) => {
        const distance = index - done.length;
        return (
          // A step has no identity of its own, only its place.
          <li key={index} ref={distance === 0 ? now : null}>
            <button
              type="button"
              aria-current={distance === 0 ? 'step' : undefined}
              data-tutorial-id={`history.${String(index)}`}
              onClick={() => {
                attempt(() => {
                  session.walk(distance);
                });
              }}
              className={`list-row ${distance > 0 ? 'text-soft italic' : ''}`}
            >
              {command === null
                ? t('panel.history.start')
                : translateDynamic(t, `command.${command}`, 'command.unknown')}
            </button>
          </li>
        );
      })}
    </ol>
  );
}
