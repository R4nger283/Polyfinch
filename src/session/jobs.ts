import { carryOut, type Answer, type Job } from './job';
import { isTooMuchToKeep } from './memory';
import { parsePrintCheck, type PrintCheck } from './printCheck';
import { callCore, toCoreError } from './problems';
import { CoreError, type ExportOptions, type ImportOptions, type PrintOptions } from './types';

/** Thrown when the user has called a job off. Nothing has to be said about it. */
export class JobCancelled extends Error {
  constructor() {
    super('The job was cancelled');
    this.name = 'JobCancelled';
  }
}

export interface JobControl {
  signal?: AbortSignal;
  /**
   * Called only when the job takes long enough to be worth showing: at its beginning, and later
   * with how much is done, from 0 to 1. Null means that nobody knows.
   */
  onProgress?: (part: number | null) => void;
}

/**
 * Work that would hold up the window. It needs only bytes, never the open document, so the user
 * can go on meanwhile, and whoever asked decides what becomes of the result. Small jobs are done
 * at once: a worker takes longer to start.
 */
export interface Jobs {
  /** A `.polyfinch` file with the same content, small for the disk. */
  tighten(file: Uint8Array, control?: JobControl): Promise<Uint8Array>;
  /** The opposite: quick to open. Refuses what is no such file. */
  loosen(file: Uint8Array, control?: JobControl): Promise<Uint8Array>;
  /** Reads a file of another program, for `CoreSession.addParcel`. */
  readFile(file: Uint8Array, options: ImportOptions, control?: JobControl): Promise<Uint8Array>;
  /**
   * Writes a file for another program from what `CoreSession.snapshot` gives. `triangles` says
   * how much there is to do: with effects a small file can mean a large model.
   */
  convertFile(
    snapshot: Uint8Array,
    options: ExportOptions,
    triangles: number,
    control?: JobControl,
  ): Promise<Uint8Array>;
  /** Looks whether what `CoreSession.snapshot` gives can be printed in 3D as it is. */
  checkPrint(
    snapshot: Uint8Array,
    options: PrintOptions,
    control?: JobControl,
  ): Promise<PrintCheck>;
  /**
   * Answers a question of the core about effects. Empty when it builds on an earlier question
   * that another worker got.
   */
  calculate(question: Uint8Array, control?: JobControl): Promise<Uint8Array>;
  /** Answers a question of the core about surfaces: see `CoreSession.prepare`. */
  makeAhead(question: Uint8Array, control?: JobControl): Promise<Uint8Array>;
}

const LARGE_FILE = 512 * 1024;
const MANY_TRIANGLES = 20_000;
/** The memory of a worker never shrinks, so one that is not needed goes. */
const IDLE_MS = 20_000;

export interface WorkerLike extends Pick<Worker, 'terminate' | 'onmessage' | 'onerror'> {
  postMessage(job: Job, handedOver: Transferable[]): void;
}

const startWorker = (): WorkerLike =>
  new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' });

/** `log` hears about what the user does not have to know. */
export function createJobs(
  log: (message: string) => void = () => undefined,
  start: (() => WorkerLike) | null = typeof Worker === 'undefined' ? null : startWorker,
): Jobs {
  let canStart = start !== null;
  let idle: { worker: WorkerLike; timer: ReturnType<typeof setTimeout> } | null = null;

  /** Null when there cannot be one; then the window does the work, slowly but surely. */
  async function takeWorker(): Promise<WorkerLike | null> {
    if (idle) {
      const { worker, timer } = idle;
      clearTimeout(timer);
      idle = null;
      return worker;
    }
    if (!start || !canStart) return null;
    let worker: WorkerLike | undefined;
    try {
      const started = start();
      worker = started;
      await new Promise<void>((resolve, reject) => {
        listen(started, reject, (answer) => {
          if (answer.kind === 'ready') resolve();
          else reject(new Error(answer.kind === 'crashed' ? answer.detail : answer.kind));
        });
      });
      return started;
    } catch (error) {
      worker?.terminate();
      canStart = false;
      log(`There is no worker, the window does its work: ${String(error)}`);
      return null;
    }
  }

  function putBack(worker: WorkerLike, memory = 0) {
    if (idle || isTooMuchToKeep(memory)) {
      worker.terminate();
      return;
    }
    const timer = setTimeout(() => {
      worker.terminate();
      idle = null;
    }, IDLE_MS);
    idle = { worker, timer };
  }

  async function run(job: Job, isLarge: boolean, control: JobControl = {}): Promise<Uint8Array> {
    const { signal, onProgress } = control;
    const atOnce = () => callCore(() => carryOut(job, () => undefined));
    if (!isLarge || !canStart) return atOnce();
    onProgress?.(null);
    const taking = takeWorker();
    const worker = await Promise.race([taking, whenAborted(signal)]);
    if (worker === 'aborted') {
      // It goes on starting, for the next job.
      void taking.then((late) => {
        if (late) putBack(late);
      });
      throw new JobCancelled();
    }
    if (!worker) return atOnce();

    return new Promise((resolve, reject) => {
      const giveUp = (error: Error) => {
        worker.terminate();
        end(() => {
          reject(error);
        });
      };
      const cancel = () => {
        giveUp(new JobCancelled());
      };
      function end(answer: () => void) {
        signal?.removeEventListener('abort', cancel);
        answer();
      }
      const crash = (cause: unknown) => {
        log(`A worker has crashed: ${String(cause)}`);
        const error = new CoreError('job.crashed', 'error.job.crashed');
        giveUp(error);
      };
      signal?.addEventListener('abort', cancel);
      listen(worker, crash, (answer) => {
        switch (answer.kind) {
          case 'progress':
            onProgress?.(answer.part);
            break;
          case 'crashed':
            crash(answer.detail);
            break;
          case 'done':
          case 'refused':
            putBack(worker, answer.memory);
            end(() => {
              if (answer.kind === 'done') resolve(answer.result);
              else reject(toCoreError(answer.report, 'job.crashed'));
            });
            break;
          case 'ready':
            break;
        }
      });
      // Copied, not handed over: the window still needs most of these bytes afterwards. A
      // question to the core it does not, and with the geometry it may be a large one.
      worker.postMessage(job, isQuestion(job) ? [job.file.buffer] : []);
    });
  }

  const isQuestion = ({ name }: Job) => name === 'calculate' || name === 'makeAhead';
  const isLargeFile = (file: Uint8Array) => file.length > LARGE_FILE;
  return {
    tighten: (file, control) =>
      run({ name: 'tighten', file, options: '' }, isLargeFile(file), control),
    loosen: (file, control) =>
      run({ name: 'loosen', file, options: '' }, isLargeFile(file), control),
    readFile: (file, options, control) =>
      run(
        { name: 'readFile', file, options: JSON.stringify(options) },
        // A drawing is small however much there is to do: its lines still have to become a body.
        isLargeFile(file) || options.format === 'svg',
        control,
      ),
    convertFile: (file, options, triangles, control) =>
      run(
        { name: 'convertFile', file, options: JSON.stringify(options) },
        isLargeFile(file) || triangles > MANY_TRIANGLES,
        control,
      ),
    // How long it takes cannot be told from the size: effects and repairs are tried as well.
    checkPrint: async (file, options, control) =>
      parsePrintCheck(
        await run({ name: 'checkPrint', file, options: JSON.stringify(options) }, true, control),
      ),
    // The core has already decided that it takes too long for the window.
    calculate: (file, control) => run({ name: 'calculate', file, options: '' }, true, control),
    makeAhead: (file, control) => run({ name: 'makeAhead', file, options: '' }, true, control),
  };
}

function whenAborted(signal: AbortSignal | undefined): Promise<'aborted'> {
  return new Promise((resolve) => {
    if (signal?.aborted) resolve('aborted');
    signal?.addEventListener('abort', () => {
      resolve('aborted');
    });
  });
}

function listen(
  worker: WorkerLike,
  onFailure: (cause: Error) => void,
  onAnswer: (answer: Answer) => void,
): void {
  worker.onmessage = ({ data }: MessageEvent<Answer>) => {
    onAnswer(data);
  };
  // The file of the worker did not load, or its memory was not enough.
  worker.onerror = (event) => {
    event.preventDefault();
    onFailure(new Error(event.message || 'the worker did not load'));
  };
}
