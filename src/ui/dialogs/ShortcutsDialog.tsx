import { useState, type KeyboardEvent } from 'react';
import { useTranslation } from 'react-i18next';
import { Dialog } from '../components/Dialog';
import { useUi } from '../state/store';
import { tools, visibleTools, type ToolDefinition } from '../tools/registry';
import { canBeShortcut, findByShortcut, shortcutFrom } from '../tools/shortcuts';
import { toolText } from '../tools/toolText';
import { useShortcutText } from '../tools/useShortcutText';

/** All keys at a glance; in advanced mode a click on one changes it. */
export function ShortcutsDialog() {
  const { t } = useTranslation();
  const { level, shortcuts } = useUi((state) => state.settings);
  const { changeSettings, openDialog } = useUi.getState();
  /** The tool that waits for its new keys. */
  const [waiting, setWaiting] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  function onKeyDown(event: KeyboardEvent, tool: ToolDefinition) {
    if (waiting !== tool.id || event.key === 'Tab') return;
    event.preventDefault();
    // Only Shift so far: the real key is still to come.
    if (['Shift', 'Control', 'Alt', 'Meta'].includes(event.key)) return;
    setWaiting(null);
    if (event.key === 'Escape') return;
    if (!canBeShortcut(event)) {
      setProblem(t('shortcuts.notPossible'));
      return;
    }
    const other = findByShortcut(tools, event, shortcuts);
    if (other && other.id !== tool.id) {
      setProblem(t('shortcuts.taken', { name: toolText(t, other, 'name') }));
      return;
    }
    changeSettings({ shortcuts: { ...shortcuts, [tool.id]: shortcutFrom(event) } });
  }

  return (
    <Dialog
      wide
      tutorialId="dialog.shortcuts"
      title={t('tool.shortcuts.name')}
      description={t(level === 'advanced' ? 'shortcuts.howTo' : 'tool.shortcuts.description')}
      onEscape={() => {
        setWaiting(null);
        return waiting === null;
      }}
      onClose={() => {
        openDialog(null);
      }}
      actions={
        Object.keys(shortcuts).length > 0 && (
          <button
            type="button"
            data-tutorial-id="shortcuts.reset"
            onClick={() => {
              changeSettings({ shortcuts: {} });
              setProblem(null);
            }}
            className="button"
          >
            {t('shortcuts.reset')}
          </button>
        )
      }
    >
      <p role="status" className="font-medium empty:hidden">
        {problem}
      </p>
      <ul className="mt-2 grid grid-cols-2 gap-x-8">
        {visibleTools(tools, level).map((tool) => (
          <li
            key={tool.id}
            className="flex min-h-10 items-center gap-2 border-b border-line text-small"
          >
            <tool.icon size={18} aria-hidden />
            <span className="grow">{toolText(t, tool, 'name')}</span>
            <Keys
              tool={tool}
              isWaiting={waiting === tool.id}
              onStart={
                level === 'advanced'
                  ? () => {
                      setProblem(null);
                      setWaiting(tool.id);
                    }
                  : undefined
              }
              onKeyDown={(event) => {
                onKeyDown(event, tool);
              }}
              onBlur={() => {
                setWaiting(null);
              }}
            />
          </li>
        ))}
      </ul>
    </Dialog>
  );
}

interface KeysProps {
  tool: ToolDefinition;
  isWaiting: boolean;
  /** Missing when the keys cannot be changed. */
  onStart?: () => void;
  onKeyDown: (event: KeyboardEvent) => void;
  onBlur: () => void;
}

function Keys({ tool, isWaiting, onStart, onKeyDown, onBlur }: KeysProps) {
  const { t } = useTranslation();
  const text = useShortcutText(tool) ?? '–';
  if (!onStart) return <kbd className="key">{text}</kbd>;
  return (
    <button
      type="button"
      aria-label={t('shortcuts.change', { name: toolText(t, tool, 'name'), keys: text })}
      data-tutorial-id={`shortcuts.${tool.id}`}
      data-waiting={isWaiting}
      onClick={onStart}
      onKeyDown={onKeyDown}
      onBlur={onBlur}
      className="key min-h-8 min-w-12 hover:bg-raised data-[waiting=true]:border-accent"
    >
      {isWaiting ? t('shortcuts.press') : text}
    </button>
  );
}
