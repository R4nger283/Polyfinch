import type { ReactNode } from 'react';

/** A few things that belong together, above the 3D view. */
export const Chip = ({ children }: { children: ReactNode }) => (
  <div className="overlay pointer-events-auto relative flex items-center gap-1">{children}</div>
);
