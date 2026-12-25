import { useEffect, useState, type RefObject } from 'react';

import { ALWAYS_ALL, SPARE } from './rows';

/** Moves of fewer rows change nothing: there are spare ones on both sides. */
const STEP = SPARE / 3;

/** The first and the last row of a list that can be seen, or nearly. */
export function useSeenRows(list: RefObject<HTMLElement | null>, total: number) {
  const [seen, setSeen] = useState({ first: 0, last: SPARE });
  useEffect(() => {
    const element = list.current;
    if (!element || total <= ALWAYS_ALL) return;
    const look = () => {
      const { scrollTop, clientHeight, scrollHeight } = element;
      const height = scrollHeight / total;
      // Nothing has a height in a closed panel.
      if (height === 0) return;
      const first = Math.floor(scrollTop / height);
      const last = Math.ceil((scrollTop + clientHeight) / height);
      const isNear = (a: number, b: number) => Math.abs(a - b) < STEP;
      setSeen((old) =>
        isNear(old.first, first) && isNear(old.last, last) ? old : { first, last },
      );
    };
    look();
    element.addEventListener('scroll', look, { passive: true });
    const observer = new ResizeObserver(look);
    observer.observe(element);
    return () => {
      element.removeEventListener('scroll', look);
      observer.disconnect();
    };
  }, [list, total]);
  return seen;
}
