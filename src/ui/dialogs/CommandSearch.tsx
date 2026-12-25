import { GraduationCap } from 'lucide-react';
import { useRef, useState, type KeyboardEvent } from 'react';
import { useTranslation } from 'react-i18next';
import { Dialog } from '../components/Dialog';
import { KeyText } from '../components/KeyText';
import { blenderName, toolText } from '../tools/toolText';
import { useUi } from '../state/store';
import type { ToolContext, ToolDefinition } from '../tools/registry';
import { runTool } from '../tools/runTool';
import { useShortcutText } from '../tools/useShortcutText';
import { useLessons, type LessonLink } from '../useLessons';
import { findCommands, type Entry } from './commandEntries';

/**
 * Every tool by its name, also by its Blender name, and every lesson by its title. Typing narrows
 * the list, Enter runs, Shift + Enter opens the lesson of a tool.
 */
export function CommandSearch({ context }: { context: ToolContext | null }) {
  const { t } = useTranslation();
  const level = useUi((state) => state.settings.level);
  const openDialog = useUi((state) => state.openDialog);
  const [query, setQuery] = useState('');
  const [chosen, setChosen] = useState(0);
  const list = useRef<HTMLUListElement>(null);
  const lessons = useLessons();

  const found = findCommands(t, query, level, lessons);
  const taught = found[chosen]?.tool ? found[chosen].lesson : null;

  function run({ tool, lesson }: Entry) {
    // Closed first: the tool may open a window of its own or put the focus somewhere.
    openDialog(null);
    if (!tool) lesson.open();
    else if (context) runTool(tool, context);
  }
  function learn(lesson: LessonLink) {
    openDialog(null);
    lesson.open();
  }
  function choose(index: number) {
    const next = Math.min(Math.max(index, 0), found.length - 1);
    setChosen(next);
    list.current?.children[next]?.scrollIntoView({ block: 'nearest' });
  }
  function onKeyDown(event: KeyboardEvent) {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      choose(chosen + (event.key === 'ArrowDown' ? 1 : -1));
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const entry = found[chosen];
      if (event.shiftKey && taught) learn(taught);
      else if (entry) run(entry);
    }
  }

  return (
    <Dialog
      tutorialId="dialog.commands"
      title={t('tool.commandSearch.name')}
      onClose={() => {
        openDialog(null);
      }}
    >
      <input
        autoFocus
        type="text"
        role="combobox"
        aria-expanded
        aria-controls="command-list"
        aria-activedescendant={found[chosen] && `command-${found[chosen].id}`}
        aria-label={t('commandSearch.placeholder')}
        aria-describedby="command-lesson"
        placeholder={t('commandSearch.placeholder')}
        autoComplete="off"
        spellCheck={false}
        data-tutorial-id="commands.query"
        value={query}
        onChange={(event) => {
          setQuery(event.currentTarget.value);
          setChosen(0);
        }}
        onKeyDown={onKeyDown}
        className="field min-h-10"
      />
      <ul ref={list} id="command-list" role="listbox" className="-mx-2 mt-3 h-80 overflow-y-auto">
        {found.map((entry, index) => {
          const shared = {
            isChosen: index === chosen,
            onRun() {
              run(entry);
            },
          };
          return entry.tool ? (
            <Row key={entry.id} {...shared} {...entry} onLearn={learn} />
          ) : (
            <LessonRow key={entry.id} {...shared} {...entry} />
          );
        })}
        {found.length === 0 && (
          <li className="px-2 py-2 text-soft">{t('commandSearch.nothing')}</li>
        )}
      </ul>
      {/* Always there, so that the window keeps its size. */}
      <p id="command-lesson" className="mt-2 h-7 truncate text-small/7 text-soft">
        {taught && <KeyText text={t('commandSearch.lessonKey', { title: taught.title })} />}
      </p>
    </Dialog>
  );
}

interface RowProps {
  tool: ToolDefinition;
  lesson: LessonLink | null;
  isChosen: boolean;
  onRun: () => void;
  onLearn: (lesson: LessonLink) => void;
}

function Row({ tool, lesson, isChosen, onRun, onLearn }: RowProps) {
  const { t } = useTranslation();
  const shortcut = useShortcutText(tool);
  const name = toolText(t, tool, 'name');
  const blender = blenderName(t, tool);
  return (
    <li
      id={`command-${tool.id}`}
      role="option"
      aria-selected={isChosen}
      data-tutorial-id={`command.${tool.id}`}
      onClick={onRun}
      className="menu-item"
    >
      <tool.icon size={18} aria-hidden />
      <span className="min-w-0 grow truncate">
        {name}
        {blender && blender !== name && <span className="text-soft"> ({blender})</span>}
      </span>
      {lesson && (
        // For the mouse only: Shift + Enter does the same, and the focus stays in the text field.
        <button
          type="button"
          tabIndex={-1}
          title={lesson.title}
          data-tutorial-id={`command.${tool.id}.lesson`}
          onClick={(event) => {
            event.stopPropagation();
            onLearn(lesson);
          }}
          className="flex min-h-8 items-center gap-1.5 rounded-md px-2 text-small text-soft hover:bg-bench hover:text-ink"
        >
          <GraduationCap size={16} aria-hidden />
          {t('tutorial.open')}
        </button>
      )}
      {tool.level === 'advanced' && <span className="tag">{t('level.advanced')}</span>}
      {shortcut && <kbd className="key">{shortcut}</kbd>}
    </li>
  );
}

type LessonRowProps = Pick<RowProps, 'isChosen' | 'onRun'> & { id: string; lesson: LessonLink };

function LessonRow({ id, lesson, isChosen, onRun }: LessonRowProps) {
  const { t } = useTranslation();
  return (
    <li
      id={`command-${id}`}
      role="option"
      aria-selected={isChosen}
      data-tutorial-id={`command.${id}`}
      onClick={onRun}
      className="menu-item"
    >
      <GraduationCap size={18} aria-hidden className="text-accent" />
      <span className="min-w-0 grow truncate">{lesson.title}</span>
      <span className="tag">{t('tutorial.label')}</span>
    </li>
  );
}
