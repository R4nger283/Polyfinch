import type { JobControl } from '../../session';
import { useUi } from '../state/store';

export type JobKind = 'opening' | 'importing' | 'layingOut' | 'refining' | 'saving' | 'exporting';

/** Work that goes on beside the window, for as long as somebody may be waiting for it. */
export interface RunningJob {
  id: number;
  kind: JobKind;
  /** Of the file, or what it is about. Empty where the text says enough. */
  name: string;
  /** From 0 to 1; null while nobody knows. */
  part: number | null;
  /** Null when it cannot be called off. */
  cancel: (() => void) | null;
}

/**
 * Until the file is there the user has to wait: whatever they did meanwhile would get lost or
 * land in the wrong document. Writing a file starts from a copy, so there everything goes on.
 */
export const holdsUpWindow = ({ kind }: Pick<RunningJob, 'kind'>) =>
  kind !== 'saving' && kind !== 'exporting';

/** What is over sooner is not worth a message. */
const SHOW_AFTER_MS = 400;

let lastId = 0;
const running = new Set<{ job: RunningJob; done: Promise<unknown> }>();

/** Shows the work while it takes a while, with a way to call it off. */
export async function withJob<T>(
  kind: JobKind,
  name: string,
  work: (control: JobControl) => Promise<T>,
): Promise<T> {
  const controller = new AbortController();
  const cancel = () => {
    controller.abort();
  };
  // Nobody saves by mistake, and a file that was not written after all would be a bad surprise.
  const job: RunningJob = {
    ...{ id: ++lastId, kind, name, part: null },
    cancel: kind === 'saving' ? null : cancel,
  };
  let isShown = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const publish = () => {
    isShown = true;
    useUi.setState(({ jobs }) => ({
      jobs: jobs.some(({ id }) => id === job.id)
        ? jobs.map((known) => (known.id === job.id ? { ...job } : known))
        : [...jobs, { ...job }],
    }));
  };
  const onProgress = (part: number | null) => {
    job.part = part;
    if (isShown || holdsUpWindow(job)) publish();
    else timer ??= setTimeout(publish, SHOW_AFTER_MS);
  };
  const done = work({ signal: controller.signal, onProgress });
  const entry = { job, done };
  running.add(entry);
  try {
    return await done;
  } finally {
    clearTimeout(timer);
    running.delete(entry);
    if (isShown) {
      useUi.setState(({ jobs }) => ({ jobs: jobs.filter(({ id }) => id !== job.id) }));
    }
  }
}

/** Before the window closes: what is being written gets finished, what is being read does not. */
export async function finishJobs(): Promise<void> {
  const all = [...running];
  for (const { job } of all) if (holdsUpWindow(job)) job.cancel?.();
  await Promise.allSettled(all.map(({ done }) => done));
}
