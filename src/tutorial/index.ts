/**
 * The way into the lessons for the program: `openTutorial` once, `LessonLayer` on the screen.
 * Nothing else in the program knows about this folder.
 */
import type { CoreSession } from '../session';
import type { Project } from '../ui/project/project';
import { useUi } from '../ui/state/store';
import { tools } from '../ui/tools/registry';
import { createTutorial, type Tutorial } from './engine';
import { loadLessons, readStartScene } from './lessons';
import { isTarget } from './targets';

export type { ResolvedHints, Tutorial, TutorialSnapshot } from './engine';
export { LessonLayer } from './ui/LessonLayer';

export interface OpenTutorialOptions {
  session: CoreSession;
  project: Pick<Project, 'begin' | 'beginWith'>;
  /** The contents of `progress.json`, or null when there is none yet. */
  progress: string | null;
  saveProgress(contents: string): void;
  /** A lesson that cannot be taken, for the log. The others work. */
  onProblem(problem: string): void;
}

export function openTutorial(options: OpenTutorialOptions): Tutorial {
  const { session, project, progress } = options;
  const { lessons, problems } = loadLessons({ targets: (id) => isTarget(id, tools) });
  problems.forEach((problem) => {
    options.onProblem(problem);
  });
  const tutorial = createTutorial({
    ...{ session, lessons, progress },
    saveProgress: (contents) => {
      options.saveProgress(contents);
    },
    now: () => performance.now(),
    async openScene({ id, startScene }) {
      const isOpen = await (startScene === undefined
        ? beginNew()
        : project.beginWith(() => readStartScene(id, startScene)));
      // Lessons are written for the window of a new user: with the measuring tool, for example, a
      // click selects nothing.
      if (isOpen) useUi.setState({ activeTool: 'move', shading: 'solid', flatView: false });
      return isOpen;
    },
  });
  tutorial.subscribe(() => {
    const fixedShapeScale = tutorial.getSnapshot().phase === 'running' ? 1 : null;
    if (useUi.getState().fixedShapeScale !== fixedShapeScale) useUi.setState({ fixedShapeScale });
  });
  return tutorial;

  /** `begin` asks about unsaved work and does not say what the answer was. */
  async function beginNew(): Promise<boolean> {
    let isNew = false;
    const stop = session.subscribe(({ kind }) => {
      isNew ||= kind === 'reset';
    });
    await project.begin();
    stop();
    return isNew;
  }
}
