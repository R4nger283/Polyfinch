import { Provider as HintProvider } from '@radix-ui/react-tooltip';
import { Suspense, use, useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import type { CoreSession } from '../session';
import type { Viewport } from '../viewport';
import { Dialogs } from './dialogs/Dialogs';
import { ErrorBoundary } from './errors/ErrorBoundary';
import { ErrorScreen } from './errors/ErrorScreen';
import { reportFatal } from './errors/report';
import type { Guide } from './guide';
import { JobWindow } from './jobs/JobWindow';
import { GuideStrip } from './layout/GuideStrip';
import { SidePanels } from './layout/SidePanels';
import { Toolbar } from './layout/Toolbar';
import { TopBar } from './layout/TopBar';
import type { Project } from './project/project';
import { useUi } from './state/store';
import { useTips } from './tips/useTips';
import { DropZone } from './transfer/DropZone';
import { useToolShortcuts } from './tools/useToolShortcuts';
import { ViewportPane } from './view/ViewportPane';
import { WithGuide } from './WithGuide';

export interface Work {
  session: CoreSession;
  project: Project;
  guide: Guide;
}

/** The promise must be created once, outside React: `use` would wait again for a new one. */
export function App({ work }: { work: Promise<Work> }) {
  return (
    <ErrorBoundary>
      <Suspense fallback={<Loading />}>
        <WithGuide work={work}>
          <Workspace work={work} />
        </WithGuide>
      </Suspense>
    </ErrorBoundary>
  );
}

function Workspace({ work }: { work: Promise<Work> }) {
  const { session, project, guide } = use(work);
  const { progress } = useSyncExternalStore(guide.subscribe, guide.getSnapshot);
  const isListOpen = useUi((state) => state.dialog === 'lessons');
  const openDialog = useUi((state) => state.openDialog);
  const fatal = useUi((state) => state.fatal);
  const [viewport, setViewport] = useState<Viewport | null>(null);
  const context = useMemo(
    () => viewport && { session, project, viewport },
    [session, project, viewport],
  );
  useToolShortcuts(context);
  useTips(session, viewport, guide);
  useEffect(() => {
    // Saving wants a picture of the model, and only the 3D view can make one.
    useUi.setState({ viewport });
  }, [viewport]);
  if (fatal) return <ErrorScreen problem={fatal} />;
  return (
    <HintProvider delayDuration={400}>
      <div className="flex h-full flex-col gap-2 p-2">
        <TopBar session={session} context={context} />
        <div className="flex min-h-0 grow gap-2">
          <Toolbar context={context} />
          <ViewportPane {...{ session, viewport, context }} onViewport={setViewport} />
          <SidePanels session={session} context={context} />
        </div>
        <GuideStrip context={context} />
      </div>
      <DropZone context={context} />
      <Dialogs
        {...{ context, project, progress }}
        lessons={guide.lessons}
        onLesson={(id, from) => {
          guide.start(id, from).catch(reportFatal);
        }}
      />
      <JobWindow />
      <guide.Layer
        {...{ viewport, isListOpen }}
        onListOpen={(isOpen) => {
          openDialog(isOpen ? 'lessons' : null);
        }}
      />
    </HintProvider>
  );
}

function Loading() {
  const { t } = useTranslation();
  return (
    <p role="status" className="appear-late grid h-full place-items-center text-body text-soft">
      {t('app.loading')}
    </p>
  );
}
