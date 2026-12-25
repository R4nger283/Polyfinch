import { use, useSyncExternalStore } from 'react';
import { reportFatal } from './errors/report';
import { GuideContext } from './guide';
import { useUi } from './state/store';
import { lessonStart, type LessonCard } from './welcome/startScreen';

/** A lesson as it is shown where something leads to it. */
export interface LessonLink {
  id: string;
  title: string;
  summary: string;
  /** Begins it, or goes on where it was left. Asks first when there is unsaved work. */
  open: () => void;
}

export interface Lessons {
  all: readonly LessonLink[];
  /**
   * The lesson that teaches the first of these that is taught at all, by `data-tutorial-id`. Null
   * while a lesson runs: it points at these very buttons, and nobody wants to lose it by accident.
   */
  about: (tutorialIds: readonly string[]) => LessonLink | null;
}

/** The way from a button, a hint or the command search to the lessons. */
export function useLessons(): Lessons {
  const guide = use(GuideContext);
  const { phase, progress } = useSyncExternalStore(guide.subscribe, guide.getSnapshot);
  const language = useUi((state) => state.settings.language);
  const linkTo = ({ id, title, summary }: LessonCard): LessonLink => ({
    ...{ id, title: title[language], summary: summary[language] },
    open() {
      guide.start(id, lessonStart(id, progress)).catch(reportFatal);
    },
  });
  return {
    all: guide.lessons.map(linkTo),
    about(tutorialIds) {
      if (phase === 'running') return null;
      const [lesson] = tutorialIds.flatMap((id) => guide.lessonFor(id) ?? []);
      return lesson ? linkTo(lesson) : null;
    },
  };
}
