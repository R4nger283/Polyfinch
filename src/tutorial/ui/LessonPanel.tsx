import { Check, GraduationCap, Lightbulb, X } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import type { Language } from '../../ui/i18n/language';
import { attempt } from '../../ui/tools/runTool';
import type { Tutorial, TutorialSnapshot } from '../engine';
import type { Lesson, LessonText } from '../types';
import { RichText } from './RichText';

type Running = Extract<TutorialSnapshot, { phase: 'running' }>;

interface LessonPanelProps {
  tutorial: Tutorial;
  language: Language;
}

/** One step at a time: what to do, and three ways out for whoever is stuck. */
export function StepPanel({
  tutorial,
  language,
  running,
  onRebuild,
}: LessonPanelProps & { running: Running; onRebuild: () => void }) {
  const { t } = useTranslation();
  /** The step whose scene the history no longer has. */
  const [lost, setLost] = useState<string | null>(null);
  const { lesson, index, step, hint, isStuck } = running;
  const isRead = step.complete.type === 'manual';
  const count = lesson.steps.length;
  return (
    <Frame
      title={lesson.title[language]}
      icon={<GraduationCap size={18} aria-hidden />}
      onClose={tutorial.stop}
    >
      <div className="flex items-center gap-2 text-small text-soft">
        <span className="whitespace-nowrap">{t('tutorial.step', { step: index + 1, count })}</span>
        <span aria-hidden className="h-1 grow overflow-hidden rounded-full bg-bench">
          <span
            className="block h-full rounded-full bg-guide"
            style={{ width: `${String(((index + 1) / count) * 100)}%` }}
          />
        </span>
      </div>
      <p aria-live="polite" className="text-mode">
        <RichText text={step.text} language={language} />
      </p>
      {step.hint && hint && <Advice text={step.hint} language={language} />}
      {isStuck && <p className="font-medium">{t('tutorial.stuck')}</p>}
      {lost === step.id && (
        <Rebuild
          onRebuild={() => {
            setLost(null);
            onRebuild();
          }}
        />
      )}
      {isRead ? (
        <button
          type="button"
          data-tutorial-id="lesson.next"
          onClick={tutorial.next}
          className="button button-main"
        >
          {t('tutorial.next')}
        </button>
      ) : (
        <>
          <button
            type="button"
            data-tutorial-id="lesson.doIt"
            onClick={() => {
              attempt(() => {
                if (!tutorial.doStep()) setLost(step.id);
              });
            }}
            className="button"
          >
            {t('tutorial.doIt')}
          </button>
          <div className="flex flex-wrap gap-x-1 text-small text-soft">
            {step.hint && !hint && (
              <Quiet id="lesson.hint" onClick={tutorial.showHint}>
                {t('tutorial.hint')}
              </Quiet>
            )}
            <Quiet
              id="lesson.restart"
              onClick={() => {
                attempt(() => {
                  setLost(tutorial.restartStep() ? null : step.id);
                });
              }}
            >
              {t('tutorial.restart')}
            </Quiet>
            <Quiet id="lesson.skip" onClick={tutorial.skip}>
              {t('tutorial.skip')}
            </Quiet>
          </div>
        </>
      )}
    </Frame>
  );
}

interface CompletedPanelProps extends LessonPanelProps {
  lesson: Lesson;
  onStart: (id: string) => void;
  onList: () => void;
}

export function CompletedPanel({
  tutorial,
  language,
  lesson,
  onStart,
  onList,
}: CompletedPanelProps) {
  const { t } = useTranslation();
  const isAlone = lesson.kind === 'challenge';
  const following = tutorial.lessons[tutorial.lessons.indexOf(lesson) + 1];
  return (
    <Frame
      title={t(isAlone ? 'tutorial.challengeFinished' : 'tutorial.finished')}
      icon={<Check size={18} aria-hidden />}
      onClose={tutorial.stop}
    >
      <p aria-live="polite" className="text-mode">
        {t(isAlone ? 'tutorial.challengeFinishedText' : 'tutorial.finishedText', {
          title: lesson.title[language],
        })}
      </p>
      {following && (
        <button
          type="button"
          data-tutorial-id="lesson.following"
          onClick={() => {
            onStart(following.id);
          }}
          className="button button-main whitespace-normal"
        >
          {t('tutorial.following', { title: following.title[language] })}
        </button>
      )}
      <button type="button" data-tutorial-id="lesson.list" onClick={onList} className="button">
        {t('tutorial.all')}
      </button>
    </Frame>
  );
}

interface RebuildProps {
  /** Without it: the history no longer leads to where the step began. */
  reason?: 'cannotRestart' | 'noExample';
  onRebuild: () => void;
}

/** The way out when only a new scene helps. Work that is not saved is asked about first. */
export function Rebuild({ reason = 'cannotRestart', onRebuild }: RebuildProps) {
  const { t } = useTranslation();
  return (
    <>
      <p className="font-medium">
        {t(reason === 'noExample' ? 'tutorial.noExample' : 'tutorial.cannotRestart')}
      </p>
      <button
        type="button"
        data-tutorial-id="lesson.rebuild"
        onClick={onRebuild}
        className="button button-main"
      >
        {t('tutorial.rebuild')}
      </button>
    </>
  );
}

export function Advice({ text, language }: { text: LessonText; language: Language }) {
  return (
    <p className="flex gap-2 rounded-lg bg-raised px-2.5 py-2">
      <Lightbulb size={16} aria-hidden className="mt-0.5 shrink-0 text-guide" />
      <span>
        <RichText text={text} language={language} />
      </span>
    </p>
  );
}

interface FrameProps {
  title: string;
  icon: ReactNode;
  onClose: () => void;
  children: ReactNode;
}

export function Frame({ title, icon, onClose, children }: FrameProps) {
  const { t } = useTranslation();
  return (
    <section
      aria-label={t('tutorial.label')}
      data-tutorial-id="lesson.panel"
      className="flex max-h-full flex-col gap-2.5 overflow-y-auto rounded-xl border border-line bg-panel p-3 shadow-md"
    >
      <header className="flex items-center gap-2">
        <span className="text-guide">{icon}</span>
        <h2 className="grow font-semibold">{title}</h2>
        <button
          type="button"
          aria-label={t('tutorial.leave')}
          title={t('tutorial.leave')}
          data-tutorial-id="lesson.leave"
          onClick={onClose}
          className="icon-button -my-1 -mr-1"
        >
          <X size={16} aria-hidden />
        </button>
      </header>
      {children}
    </section>
  );
}

export function Quiet({
  id,
  onClick,
  children,
}: {
  id: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      data-tutorial-id={id}
      onClick={onClick}
      className="min-h-8 rounded-lg px-2 hover:bg-raised hover:text-ink"
    >
      {children}
    </button>
  );
}
