import { CircleCheck, GraduationCap, Target } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Dialog } from '../../ui/components/Dialog';
import type { Language } from '../../ui/i18n/language';
import type { Tutorial, TutorialSnapshot } from '../engine';
import { stepToResume } from '../progress';

interface LessonListProps {
  tutorial: Tutorial;
  progress: TutorialSnapshot['progress'];
  language: Language;
  onStart: (id: string, from: 'beginning' | 'whereLeft') => void;
  onClose: () => void;
}

/** All lessons in their order. None is locked: whoever wants to begin with the cup may do so. */
export function LessonList({ tutorial, progress, language, onStart, onClose }: LessonListProps) {
  const { t } = useTranslation();
  const { lessons } = tutorial;
  const next = lessons.find(({ id }) => !progress.completed.includes(id));
  return (
    <Dialog
      tutorialId="dialog.lessons"
      title={t('tool.lessons.name')}
      description={t('tutorial.listText')}
      onClose={onClose}
      wide
    >
      <ol className="flex flex-col gap-2">
        {lessons.map((lesson) => {
          const { id, title, summary, minutes, kind } = lesson;
          const Icon = kind === 'challenge' ? Target : GraduationCap;
          const isDone = progress.completed.includes(id);
          const at = stepToResume(progress, lesson);
          return (
            <li
              key={id}
              className="flex items-center gap-3 rounded-lg border border-line px-3 py-2.5"
            >
              {isDone ? (
                <CircleCheck size={20} aria-label={t('tutorial.done')} className="text-accent" />
              ) : (
                <Icon size={20} aria-hidden className="text-soft" />
              )}
              <div className="grow">
                <h3 className="font-semibold">{title[language]}</h3>
                <p className="text-soft">{summary[language]}</p>
                <p className="mt-0.5 text-small text-soft">
                  {kind === 'challenge' && `${t('tutorial.challenge')} · `}
                  {t('tutorial.minutes', { count: minutes })}
                </p>
              </div>
              <div className="flex shrink-0 flex-col gap-1.5">
                <button
                  type="button"
                  data-tutorial-id={`lesson.start.${id}`}
                  onClick={() => {
                    onStart(id, at > 0 ? 'whereLeft' : 'beginning');
                  }}
                  className={`button ${lesson === next ? 'button-main' : ''}`}
                >
                  {t(at > 0 ? 'tutorial.resume' : isDone ? 'tutorial.again' : 'tutorial.start', {
                    step: at + 1,
                  })}
                </button>
                {at > 0 && (
                  <button
                    type="button"
                    data-tutorial-id={`lesson.restart.${id}`}
                    onClick={() => {
                      onStart(id, 'beginning');
                    }}
                    className="min-h-8 rounded-lg px-2 text-small text-soft hover:bg-raised hover:text-ink"
                  >
                    {t('tutorial.fromStart')}
                  </button>
                )}
              </div>
            </li>
          );
        })}
      </ol>
    </Dialog>
  );
}
