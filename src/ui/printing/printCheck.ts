import { create } from 'zustand';
import {
  CoreError,
  JobCancelled,
  type CoreSession,
  type JobControl,
  type PrintCheck,
  type PrintFinding,
  type PrintFlaw,
  type PrintPlace,
  type SessionEvent,
} from '../../session';
import type { Marks, Viewport } from '../../viewport';
import { showProblem } from '../errors/showProblem';
import { useUi } from '../state/store';

interface PrintChecking {
  /** What was found last; `empty`: there is nothing to print. Null until somebody has looked. */
  found: PrintCheck | 'empty' | 'failed' | null;
  /** The model has changed since then. */
  isStale: boolean;
  /** Null unless it takes long enough to be worth showing. */
  progress: { part: number | null } | null;
  /** The place that the 3D view shows. */
  shown: { flaw: PrintFlaw; place: number } | null;
}

const nothing: PrintChecking = { found: null, isStale: true, progress: null, shown: null };

export const usePrintCheck = create<PrintChecking>()(() => nothing);

/** Changes often come one after the other. */
const WAIT_MS = 300;
/** What is over sooner is not worth a bar. */
const SHOW_AFTER_MS = 400;

type Checked = Pick<CoreSession, 'subscribe' | 'snapshot'> & {
  jobs: Pick<CoreSession['jobs'], 'checkPrint'>;
};
type Showing = Pick<Viewport, 'setMarks' | 'focusOnMarks'>;

/** Afterwards the same would be printed as before. */
const isHarmless = ({ kind, command }: Pick<SessionEvent, 'kind' | 'command'>) =>
  kind === 'results' || /^(selection|edit)\.|\.rename$/.test(command?.name ?? '');

/**
 * Looks whether the model can be printed, and again after every change of the model or of the
 * printer, until the function that it returns is called.
 */
export function watchPrint(session: Checked, viewport: Showing): () => void {
  let running: AbortController | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function look() {
    const own = new AbortController();
    running = own;
    const progress = { part: null as number | null };
    const publish = () => {
      if (!own.signal.aborted) usePrintCheck.setState({ progress: { ...progress } });
    };
    const slow = setTimeout(publish, SHOW_AFTER_MS);
    const { printPlate, printThinnest } = useUi.getState().settings;
    let found: PrintChecking['found'];
    const control: JobControl = {
      signal: own.signal,
      onProgress(part) {
        progress.part = part;
        if (usePrintCheck.getState().progress) publish();
      },
    };
    try {
      found = await session.jobs.checkPrint(
        session.snapshot(),
        { plate: [...printPlate], thinnest: printThinnest },
        control,
      );
    } catch (error) {
      if (error instanceof JobCancelled || own.signal.aborted) return;
      const isEmpty = error instanceof CoreError && error.code === 'export.empty';
      if (!isEmpty) showProblem(error);
      found = isEmpty ? 'empty' : 'failed';
    } finally {
      clearTimeout(slow);
    }
    if (!own.signal.aborted) usePrintCheck.setState({ found, isStale: false, progress: null });
  }

  function forget() {
    clearTimeout(timer);
    running?.abort();
    running = null;
    viewport.setMarks(null);
    usePrintCheck.setState({ isStale: true, progress: null, shown: null });
  }
  function lookSoon() {
    forget();
    timer = setTimeout(() => void look(), WAIT_MS);
  }

  const leave = session.subscribe((event) => {
    if (isHarmless(event)) return;
    if (event.kind === 'reset') usePrintCheck.setState({ found: null });
    // While something is being dragged there is no end of changes.
    if (event.kind === 'preview') forget();
    else lookSoon();
  });
  const leaveSettings = useUi.subscribe(({ settings }, { settings: old }) => {
    const { printPlate, printThinnest } = settings;
    if (printPlate !== old.printPlate || printThinnest !== old.printThinnest) lookSoon();
  });
  void look();
  return () => {
    leave();
    leaveSettings();
    forget();
    usePrintCheck.setState(nothing);
  };
}

/** The lines and triangles of these places, which follow one another. */
export function marksOf({ lines, triangles }: PrintCheck, places: readonly PrintPlace[]): Marks {
  const [first, last] = [places[0], places.at(-1)];
  if (!first || !last) return { lines: new Float32Array(), triangles: new Float32Array() };
  const part = (
    all: Float32Array,
    from: PrintPlace['lines'],
    to: PrintPlace['lines'],
    size: number,
  ) => all.subarray(from[0] * size, (to[0] + to[1]) * size);
  return {
    lines: part(lines, first.lines, last.lines, 2 * 3),
    triangles: part(triangles, first.triangles, last.triangles, 3 * 3),
  };
}

/**
 * Lets all places of a finding glow and turns to the first of them; asked again to the next, and
 * after the last one it is over.
 */
export function showNext(viewport: Showing, { flaw, places }: PrintFinding): void {
  const { found, shown } = usePrintCheck.getState();
  if (!found || typeof found === 'string') return;
  const next = shown?.flaw === flaw ? shown.place + 1 : 0;
  const place = places[next];
  if (!place) {
    viewport.setMarks(null);
    usePrintCheck.setState({ shown: null });
    return;
  }
  viewport.setMarks(marksOf(found, places));
  viewport.focusOnMarks(marksOf(found, [place]), [place.object]);
  usePrintCheck.setState({ shown: { flaw, place: next } });
}
