import { CircleDot, X } from 'lucide-react';
import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import { platform } from '../../platform';
import { KeyText } from '../../ui/components/KeyText';
import { showProblem } from '../../ui/errors/showProblem';
import { useUi } from '../../ui/state/store';
import { tools } from '../../ui/tools/registry';
import { draftLesson, isNewScene, serializeDraft, type Draft } from '../recorder/draft';
import type { Tutorial } from '../engine';
import type { Recorder } from '../recorder/log';
import { isTarget } from '../targets';
import { lessonProblems } from '../validate';
import { placeOf, watchLayout } from './places';

/** The most steps that a lesson may have; `lessonProblems` says the same. */
const MOST_STEPS = 12;
const WIDTH = 288;

/** Shows the recording of a lesson, from its beginning until it is closed. */
export function RecorderLayer({ recorder, tutorial }: { recorder: Recorder; tutorial: Tutorial }) {
  const isRecording = useUi((state) => state.isRecording);
  const { recording } = useSyncExternalStore(recorder.subscribe, recorder.getSnapshot);
  const { phase } = useSyncExternalStore(tutorial.subscribe, tutorial.getSnapshot);
  useEffect(() => {
    if (isRecording) recorder.start();
    else recorder.stop();
  }, [recorder, isRecording]);
  if (!recording) return null;
  return (
    <RecorderPanel
      draft={draftLesson(recording)}
      isPrepared={!isNewScene(recording.start)}
      isRecording={isRecording}
      isLessonOpen={phase !== 'idle'}
      onClose={() => {
        useUi.getState().record(false);
        recorder.clear();
      }}
    />
  );
}

interface RecorderPanelProps {
  draft: Draft;
  /** It began with a scene that the author had made ready. */
  isPrepared: boolean;
  isRecording: boolean;
  /** Its panel is in the upper left corner. */
  isLessonOpen: boolean;
  onClose: () => void;
}

function RecorderPanel(props: RecorderPanelProps) {
  const { draft, isPrepared, isRecording, isLessonOpen, onClose } = props;
  const { t } = useTranslation();
  const language = useUi((state) => state.settings.language);
  const place = usePlace(isLessonOpen);
  const list = useRef<HTMLOListElement>(null);
  const count = draft.names.length;
  useEffect(() => {
    // The newest step stands at the end.
    list.current?.scrollTo({ top: list.current.scrollHeight });
  }, [count]);
  const known = { isDraft: true, targets: (id: string) => isTarget(id, tools) };
  const problems = lessonProblems(draft.lesson, known).filter(
    // Said in its own words below.
    (problem) => !problem.startsWith('steps:'),
  );
  return (
    <section
      aria-label={t('tool.recordLesson.name')}
      data-tutorial-id="recorder.panel"
      style={{ ...place, width: WIDTH }}
      className="fixed z-20 flex flex-col gap-2.5 rounded-xl border border-line bg-panel p-3 shadow-md"
    >
      <header className="flex items-center gap-2">
        <CircleDot size={18} aria-hidden className={isRecording ? 'text-selection' : 'text-soft'} />
        <h2 role="status" className="grow font-semibold">
          {t(isRecording ? 'recorder.on' : 'recorder.off')}
        </h2>
        <button
          type="button"
          aria-label={t('recorder.close')}
          title={t('recorder.close')}
          data-tutorial-id="recorder.close"
          onClick={onClose}
          className="icon-button -my-1 -mr-1"
        >
          <X size={16} aria-hidden />
        </button>
      </header>
      {count === 0 ? (
        <p>
          <KeyText text={t(isPrepared ? 'recorder.prepared' : 'recorder.empty')} />
        </p>
      ) : (
        <ol ref={list} className="flex max-h-36 flex-col overflow-y-auto rounded-lg bg-bench p-2">
          {draft.names.map((name, index) => (
            <li key={draft.lesson.steps[index]?.id} className="flex gap-2">
              <span className="w-5 shrink-0 text-right text-soft">{index + 1}</span>
              {name[language]}
            </li>
          ))}
        </ol>
      )}
      {count > MOST_STEPS && (
        <p className="text-small text-soft">{t('recorder.tooMany', { count, most: MOST_STEPS })}</p>
      )}
      {problems.length > 0 && (
        <p className="text-small text-soft">{t('recorder.problems', { count: problems.length })}</p>
      )}
      {count > 0 && <SaveButtons draft={draft} />}
      <button
        type="button"
        data-tutorial-id="recorder.toggle"
        onClick={() => {
          useUi.getState().record(!isRecording);
        }}
        className="button"
      >
        {t(isRecording ? 'recorder.stop' : 'recorder.again')}
      </button>
    </section>
  );
}

function SaveButtons({ draft }: { draft: Draft }) {
  const { t } = useTranslation();
  /** What became of the last copy, as long as the draft is still that one. */
  const [copied, setCopied] = useState<{ text: string; isDone: boolean } | null>(null);
  const text = serializeDraft(draft);

  async function save() {
    try {
      const file = await platform.chooseSavePlace({
        title: t('recorder.save'),
        filters: [{ label: t('recorder.fileKind'), extensions: ['json'] }],
        suggestedName: 'lesson.json',
      });
      if (!file) return;
      await platform.saveFile(file, new TextEncoder().encode(text));
      useUi.getState().notify({ kind: 'saved', name: file.name });
    } catch (error) {
      showProblem(error);
    }
  }
  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      setCopied({ text, isDone: true });
    } catch {
      // Another program may hold the clipboard; saving always works.
      setCopied({ text, isDone: false });
    }
  }
  const isCurrent = copied?.text === text;
  return (
    <div className="flex gap-2">
      <button
        type="button"
        data-tutorial-id="recorder.save"
        onClick={() => void save()}
        className="button button-main grow"
      >
        {t('recorder.save')}
      </button>
      <button
        type="button"
        data-tutorial-id="recorder.copy"
        onClick={() => void copy()}
        className="button"
      >
        {t(
          isCurrent ? (copied.isDone ? 'recorder.copied' : 'recorder.copyFailed') : 'recorder.copy',
        )}
      </button>
    </div>
  );
}

/** In the lower corner of the 3D view, on the side where it covers nothing that is needed. */
function usePlace(isLessonOpen: boolean): { left: number; bottom: number } {
  const [place, setPlace] = useState({ left: 0, bottom: 0 });
  useEffect(() => {
    function update() {
      const view = placeOf('viewport.canvas');
      if (!view) return;
      const bottom = window.innerHeight - view.top - view.height;
      const next = isLessonOpen
        ? { left: view.left + view.width - WIDTH - 36, bottom: bottom + 12 }
        : // Above the switch for the mouse and the touchpad.
          { left: view.left + 12, bottom: bottom + 68 };
      setPlace((old) => (old.left === next.left && old.bottom === next.bottom ? old : next));
    }
    const first = requestAnimationFrame(update);
    const stop = watchLayout(update);
    return () => {
      cancelAnimationFrame(first);
      stop();
    };
  }, [isLessonOpen]);
  return place;
}
