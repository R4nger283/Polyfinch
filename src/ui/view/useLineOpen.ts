import { useEffect, useState } from 'react';
import type { Viewport } from '../../viewport';

/** Whether a line is being drawn, with the knife or the pencil: undo takes back its last place. */
export function useLineOpen(viewport: Viewport | null | undefined): boolean {
  const [isOpen, setOpen] = useState(false);
  useEffect(() => {
    if (!viewport) return;
    const read = () => {
      setOpen(viewport.isLineOpen());
    };
    const stops = [viewport.subscribeKnife(read), viewport.subscribeSketch(read)];
    return () => {
      stops.forEach((stop) => {
        stop();
      });
    };
  }, [viewport]);
  return isOpen;
}
