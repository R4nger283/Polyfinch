import { useTranslation } from 'react-i18next';
import type { Command, CoreSession } from '../../session';
import { translateDynamic } from '../i18n';
import { useSessionValue } from '../scene/useSessionValue';
import { tools, type ToolContext } from '../tools/registry';
import { ToolButton } from '../tools/ToolButton';

const readHistory = (session: CoreSession) => session.history();

export function HistoryButtons({
  session,
  context,
}: {
  session: CoreSession;
  context: ToolContext | null;
}) {
  const { t } = useTranslation();
  const { undo, redo } = useSessionValue(session, readHistory);
  const next: Partial<Record<string, Command | null>> = { undo, redo };
  return (
    <div role="group" aria-label={t('edit.label')} className="flex gap-1">
      {tools
        .filter((tool) => tool.group === 'history')
        .map((tool) => {
          const command = next[tool.id];
          return (
            <ToolButton
              key={tool.id}
              tool={tool}
              context={context}
              iconSize={18}
              idle={!command}
              note={
                command
                  ? t('edit.next', {
                      name: translateDynamic(t, `command.${command.name}`, 'command.unknown'),
                    })
                  : t(tool.id === 'undo' ? 'notice.nothingToUndo' : 'notice.nothingToRedo')
              }
              className="flex min-h-9 items-center gap-2 rounded-lg px-3 text-body whitespace-nowrap hover:bg-raised aria-disabled:text-soft"
            />
          );
        })}
    </div>
  );
}
