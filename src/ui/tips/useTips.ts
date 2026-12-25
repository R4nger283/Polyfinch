import { useEffect } from 'react';
import type { CoreSession } from '../../session';
import type { Viewport } from '../../viewport';
import type { Guide } from '../guide';
import { watchForTips } from './watchTips';

/** Tips come as long as there is a 3D view to work in. */
export function useTips(session: CoreSession, viewport: Viewport | null, guide: Guide): void {
  useEffect(() => {
    if (!viewport) return;
    return watchForTips({
      ...{ session, viewport, guide },
      viewSize: () =>
        document.querySelector('[data-tutorial-id="viewport.canvas"]')?.getBoundingClientRect() ?? {
          width: 0,
          height: 0,
        },
    });
  }, [session, viewport, guide]);
}
