/**
 * The way into the lessons for the program: `openTutorial` once, `LessonLayer` on the screen.
 * Nothing else in the program knows about this folder.
 */
import type { CoreSession } from '../session';
import { showMaterials } from '../ui/color/showMaterials';
import { beginPrint } from '../ui/printing/newPrint';
import { usePrintCheck } from '../ui/printing/printCheck';
import { rowsOf, verdictOf } from '../ui/printing/rows';
import type { Project } from '../ui/project/project';
import { useUi } from '../ui/state/store';
import { tools } from '../ui/tools/registry';
import { createTutorial, scaleOf, type LessonPrint, type Tutorial } from './engine';
import { loadLessons, readStartScene } from './lessons';
import { isTarget } from './targets';
import type { Lesson } from './types';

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

/** The panel looks by itself as soon as it is open. */
const print: LessonPrint = {
  getVerdict() {
    const { found, isStale } = usePrintCheck.getState();
    if (isStale || found === null || typeof found === 'string') return null;
    return verdictOf(rowsOf(found.report));
  },
  subscribe: (listener) => usePrintCheck.subscribe(listener),
  open() {
    useUi.getState().checkPrint(true);
  },
};

export function openTutorial(options: OpenTutorialOptions): Tutorial {
  const { session, project, progress } = options;
  const { lessons, problems } = loadLessons({ targets: (id) => isTarget(id, tools) });
  problems.forEach((problem) => {
    options.onProblem(problem);
  });
  const tutorial = createTutorial({
    ...{ session, print, lessons, progress },
    saveProgress: (contents) => {
      options.saveProgress(contents);
    },
    now: () => performance.now(),
    showMaterials() {
      showMaterials();
    },
    async openScene(lesson) {
      const isOpen = await openSceneOf(lesson);
      // Lessons are written for the window of a new user: with the measuring tool, for example, a
      // click selects nothing.
      if (isOpen) useUi.setState({ activeTool: 'move', shading: 'solid', flatView: false });
      return isOpen;
    },
  });
  tutorial.subscribe(() => {
    const now = tutorial.getSnapshot();
    const fixedShapeScale = now.phase === 'running' ? scaleOf(now.lesson) : null;
    if (useUi.getState().fixedShapeScale !== fixedShapeScale) useUi.setState({ fixedShapeScale });
  });
  return tutorial;

  function openSceneOf({ id, startScene, forPrinting }: Lesson): Promise<boolean> {
    if (forPrinting) return beginPrint({ session, project });
    if (startScene === undefined) return beginNew();
    return project.beginWith(() => readStartScene(id, startScene));
  }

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
