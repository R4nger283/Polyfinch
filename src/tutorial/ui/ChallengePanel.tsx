import { Circle, CircleCheck, Target } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { Language } from '../../ui/i18n/language';
import { attempt } from '../../ui/tools/runTool';
import type { Tutorial, TutorialSnapshot } from '../engine';
import { Advice, Frame, Quiet, Rebuild } from './LessonPanel';
import { RichText } from './RichText';

interface ChallengePanelProps {
  tutorial: Tutorial;
  language: Language;
  running: Extract<TutorialSnapshot, { phase: 'running' }>;
  onRebuild: () => void;
}

/** Only the goal and what of it is there already. How to get there is up to the user. */
export function ChallengePanel({ tutorial, language, running, onRebuild }: ChallengePanelProps) {
  const { t } = useTranslation();
  /** What did not work, and only works in a scene that is built anew. */
  const [lost, setLost] = useState<'cannotRestart' | 'noExample' | null>(null);
  const { lesson, step, hint, isStuck, parts } = running;
  return (
    <Frame
      title={lesson.title[language]}
      icon={<Target size={18} aria-hidden />}
      onClose={tutorial.stop}
    >
      <p className="text-mode">
        <RichText text={lesson.summary} language={language} />
      </p>
      <ul aria-live="polite" aria-label={t('tutorial.goal')} className="flex flex-col gap-1.5">
        {lesson.steps.map(({ id, text }, index) => (
          <li key={id} data-tutorial-id={`lesson.part.${id}`} className="flex gap-2">
            {parts[index] ? (
              <CircleCheck
                size={18}
                role="img"
                aria-label={t('tutorial.done')}
                className="mt-0.5 shrink-0 text-accent"
              />
            ) : (
              <Circle
                size={18}
                role="img"
                aria-label={t('tutorial.missing')}
                className="mt-0.5 shrink-0 text-soft"
              />
            )}
            <span>
              <RichText text={text} language={language} />
            </span>
          </li>
        ))}
      </ul>
      {step.hint && hint && <Advice text={step.hint} language={language} />}
      {isStuck && <p className="font-medium">{t('tutorial.stuck')}</p>}
      {lost && (
        <Rebuild
          reason={lost}
          onRebuild={() => {
            setLost(null);
            onRebuild();
          }}
        />
      )}
      {!hint && (
        <button
          type="button"
          data-tutorial-id="lesson.hint"
          onClick={tutorial.showHint}
          className="button"
        >
          {t('tutorial.hint')}
        </button>
      )}
      <div className="flex flex-wrap gap-x-1 text-small text-soft">
        <Quiet
          id="lesson.restart"
          onClick={() => {
            attempt(() => {
              setLost(tutorial.restartStep() ? null : 'cannotRestart');
            });
          }}
        >
          {t('tutorial.fromStart')}
        </Quiet>
        <Quiet
          id="lesson.doIt"
          onClick={() => {
            attempt(() => {
              setLost(tutorial.doStep() ? null : 'noExample');
            });
          }}
        >
          {t('tutorial.doIt')}
        </Quiet>
      </div>
    </Frame>
  );
}
