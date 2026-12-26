import { useTranslation } from 'react-i18next';
import type { Command, CoreSession } from '../../session';
import { translateDynamic } from '../i18n';
import { useSessionValue } from '../scene/useSessionValue';
import { tools, type ToolContext } from '../tools/registry';
import { ToolButton } from '../tools/ToolButton';
import { useLineOpen } from '../view/useLineOpen';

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
  const isDrawing = useLineOpen(context?.viewport);
  const next: Partial<Record<string, Command | null>> = isDrawing ? {} : { undo, redo };
  return (
    <div role="group" aria-label={t('edit.label')} className="flex gap-1">
      {tools
        .filter((tool) => tool.group === 'history')
        .map((tool) => {
          const command = next[tool.id];
          const isForLine = isDrawing && tool.id === 'undo';
          const name = isForLine
            ? t('edit.lineStep')
            : command && translateDynamic(t, `command.${command.name}`, 'command.unknown');
          return (
            <ToolButton
              key={tool.id}
              tool={tool}
              context={context}
              iconSize={18}
              idle={!name}
              note={
                name
                  ? t('edit.next', { name })
                  : t(tool.id === 'undo' ? 'notice.nothingToUndo' : 'notice.nothingToRedo')
              }
              className="flex min-h-9 items-center gap-2 rounded-lg px-3 text-body whitespace-nowrap hover:bg-raised aria-disabled:text-soft"
            />
          );
        })}
    </div>
  );
}
