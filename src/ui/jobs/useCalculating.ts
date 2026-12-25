import { useEffect, useState } from 'react';
import type { CoreSession } from '../../session';

/** Most effects are there before anybody could read this. */
const SHOW_AFTER_MS = 400;

/** Whether an object has been showing an older result of its effects for a while now. */
export function useCalculating(session: CoreSession | undefined): boolean {
  const [isLong, setIsLong] = useState(false);
  useEffect(() => {
    if (!session) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const follow = () => {
      clearTimeout(timer);
      if (!session.isCalculating()) setIsLong(false);
      else {
        timer = setTimeout(() => {
          setIsLong(true);
        }, SHOW_AFTER_MS);
      }
    };
    const stop = session.watchCalculating(follow);
    return () => {
      stop();
      clearTimeout(timer);
      setIsLong(false);
    };
  }, [session]);
  return isLong;
}
