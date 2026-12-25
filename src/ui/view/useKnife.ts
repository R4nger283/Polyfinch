import { useEffect, useState } from 'react';
import type { KnifeInfo, Viewport } from '../../viewport';

/** The path that is being drawn with the knife; null while the knife is not in use. */
export function useKnife(viewport: Viewport | null | undefined): KnifeInfo | null {
  const [knife, setKnife] = useState<KnifeInfo | null>(null);
  useEffect(() => viewport?.subscribeKnife(setKnife), [viewport]);
  return knife;
}
