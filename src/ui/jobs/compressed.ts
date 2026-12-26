import type { Platform } from '../../platform';
import type { CoreSession, JobControl } from '../../session';

interface Tools {
  session: Pick<CoreSession, 'jobs'>;
  platform: Pick<Platform, 'log'>;
  /** Shows the work while it takes a while, see `withJob`. */
  working<T>(kind: 'saving', name: string, work: (control: JobControl) => Promise<T>): Promise<T>;
}

/** The bytes for the disk. Large is better than not at all. */
export async function compressed(
  tools: Tools,
  name: string,
  bytes: Uint8Array,
): Promise<Uint8Array> {
  const { session, platform } = tools;
  try {
    return await tools.working('saving', name, (control) => session.jobs.tighten(bytes, control));
  } catch (error) {
    platform.log('warn', `The file could not be compressed: ${String(error)}`);
    return bytes;
  }
}
