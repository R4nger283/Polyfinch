import { use, type ReactNode } from 'react';
import { GuideContext, type Guide } from './guide';

interface WithGuideProps {
  work: Promise<{ guide: Guide }>;
  children: ReactNode;
}

/** Every hint may lead to a lesson, so none of the components in between has to pass it on. */
export function WithGuide({ work, children }: WithGuideProps) {
  return <GuideContext value={use(work).guide}>{children}</GuideContext>;
}
