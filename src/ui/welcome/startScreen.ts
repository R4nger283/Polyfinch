/** What the program shows when it starts, and what it offers there. No React, no store. */
import type { RecentFile } from '../../platform';
import type { Language } from '../i18n/language';
import type { Settings } from '../state/settings';
import type { UiState } from '../state/store';

/** What the settings remember about the start. */
export interface StartSettings {
  /** The first questions were answered or skipped. */
  introduced: boolean;
  showWelcome: boolean;
}

export type StartScreen = 'firstStart' | 'welcome';

export interface StartFacts extends StartSettings {
  /** Something else is in front, or work that was nearly lost is still waiting for an answer. */
  isBusy: boolean;
  /** The user already has a model: recovered, opened, or begun. */
  hasWork: boolean;
}

export function startScreen(facts: StartFacts): StartScreen | 'wait' | 'none' {
  // Whoever came for a certain model wants to see it. The questions are asked at the next start.
  if (facts.hasWork) return 'none';
  if (facts.isBusy) return 'wait';
  if (!facts.introduced) return 'firstStart';
  return facts.showWelcome ? 'welcome' : 'none';
}

type StartState = Pick<
  UiState,
  'dialog' | 'unsavedQuestion' | 'fatal' | 'recoverable' | 'project'
> & { settings: StartSettings };

/** `fileCame`: a file was double-clicked. It takes a moment until it is the open document. */
export function startFacts(state: StartState, fileCame: boolean): StartFacts {
  const { settings, dialog, unsavedQuestion, fatal, recoverable, project } = state;
  return {
    introduced: settings.introduced,
    showWelcome: settings.showWelcome,
    // The recovery window closes before the work is back, but its entry stays until then.
    isBusy: Boolean(dialog ?? unsavedQuestion ?? fatal) || recoverable.length > 0,
    hasWork: fileCame || project.file !== null || project.modified,
  };
}

export interface StartOffer {
  facts(): StartFacts;
  /** Tells about every change of the facts. Returns a function that stops it. */
  subscribe(listener: () => void): () => void;
  open(screen: StartScreen): void;
}

/** Opens the right screen as soon as nothing is in the way; at most one, and only once. */
export function offerStartScreen(offer: StartOffer): void {
  let isDecided = false;
  function decide() {
    if (isDecided) return;
    const screen = startScreen(offer.facts());
    if (screen === 'wait') return;
    isDecided = true;
    if (screen !== 'none') offer.open(screen);
  }
  const stop = offer.subscribe(() => {
    decide();
    if (isDecided) stop();
  });
  decide();
  if (isDecided) stop();
}

/** Has the user made 3D models before? */
export type Experience = 'none' | 'some';

export interface Answers {
  experience: Experience;
  navigation: Settings['navigation'];
}
type AnsweredSettings = Pick<Settings, 'level' | 'navigation'>;

/** What is chosen when the questions appear: whatever is true now, also when they come again. */
export const answersFrom = ({ level, navigation }: AnsweredSettings): Answers => ({
  experience: level === 'advanced' ? 'some' : 'none',
  navigation,
});

export const settingsFrom = ({ experience, navigation }: Answers): AnsweredSettings => ({
  level: experience === 'some' ? 'advanced' : 'basic',
  navigation,
});

/** The part of a lesson that this screen shows; the lessons of `src/tutorial` fit as they are. */
export interface LessonCard {
  id: string;
  title: Readonly<Record<Language, string>>;
  summary: Readonly<Record<Language, string>>;
  minutes: number;
}
export interface LessonProgress {
  completed: readonly string[];
  /** The lesson that was left half way. */
  current: { lesson: string } | null;
}

export interface LessonOffer<T extends LessonCard> {
  lesson: T;
  reason: 'first' | 'next' | 'resume';
}

/** The one lesson that stands out; null when all of them are finished. */
export function lessonToOffer<T extends LessonCard>(
  lessons: readonly T[],
  { completed, current }: LessonProgress,
): LessonOffer<T> | null {
  const open = lessons.filter(({ id }) => !completed.includes(id));
  const begun = open.find(({ id }) => id === current?.lesson);
  if (begun) return { lesson: begun, reason: 'resume' };
  const next = open[0];
  if (!next) return null;
  return { lesson: next, reason: open.length === lessons.length ? 'first' : 'next' };
}

export const lessonStart = (id: string, { current }: LessonProgress) =>
  current?.lesson === id ? ('whereLeft' as const) : ('beginning' as const);

const RECENT_COUNT = 4;

/** Files that are gone stay in the File menu, which says so; here they would only disappoint. */
export const recentToOffer = (files: readonly RecentFile[]): RecentFile[] =>
  files.filter(({ state }) => state !== 'missing').slice(0, RECENT_COUNT);
