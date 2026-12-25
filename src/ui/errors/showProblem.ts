import { PlatformError } from '../../platform';
import { CoreError, JobCancelled } from '../../session';
import { useUi } from '../state/store';
import { isCoreCrash } from './classify';
import { reportFatal } from './report';

/** A refused file or command becomes a sentence with advice; only a crash ends the session. */
export function showProblem(error: unknown): void {
  if (error instanceof JobCancelled) return;
  const { notify } = useUi.getState();
  if (error instanceof PlatformError) notify({ kind: 'platformError', code: error.code });
  else if (error instanceof CoreError && !isCoreCrash(error)) notify({ kind: 'coreError', error });
  else reportFatal(error);
}
