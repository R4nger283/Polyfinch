import { createContext, type ComponentType } from 'react';
import type { CoreSession } from '../session';
import type { Viewport } from '../viewport';
import type { Project } from './project/project';
import type { LessonCard, LessonProgress } from './welcome/startScreen';

/**
 * What the program needs from the lessons. `src/main.tsx` hands it in, because the interface does
 * not know `src/tutorial`. All of them are plain functions, so that React can take them as they are.
 */
export interface Guide {
  readonly lessons: readonly LessonCard[];
  /** The same object until something changes. */
  getSnapshot: () => { phase: 'idle' | 'running' | 'completed'; progress: LessonProgress };
  subscribe: (listener: () => void) => () => void;
  /** The lesson that teaches what has this `data-tutorial-id`. The lessons themselves say so. */
  lessonFor: (tutorialId: string) => LessonCard | null;
  start: (id: string, from: 'beginning' | 'whereLeft') => Promise<unknown>;
  /** Everything that lessons show, and the list of them. */
  Layer: ComponentType<GuideLayerProps>;
}

export interface GuideLayerProps {
  /** Null until the 3D view exists. */
  viewport: Viewport | null;
  isListOpen: boolean;
  onListOpen: (isOpen: boolean) => void;
}

export interface GuideOptions {
  session: CoreSession;
  project: Project;
  /** What was saved last, or null. */
  progress: string | null;
  saveProgress: (contents: string) => void;
  /** Something is wrong with a lesson; for the log. */
  onProblem: (problem: string) => void;
}

export type OpenGuide = (options: GuideOptions) => Guide;

const nothing = { phase: 'idle', progress: { completed: [], current: null } } as const;

/** For whoever leads to a lesson, see `useLessons`. Until the guide is there it has none. */
export const GuideContext = createContext<Guide>({
  lessons: [],
  getSnapshot: () => nothing,
  subscribe: () => () => undefined,
  lessonFor: () => null,
  start: () => Promise.resolve(),
  Layer: () => null,
});
