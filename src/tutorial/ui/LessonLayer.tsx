import { useEffect, useState, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import type { CoreSession } from '../../session';
import { reportFatal } from '../../ui/errors/report';
import { useUi } from '../../ui/state/store';
import { useEditing } from '../../ui/tools/useEditing';
import type { Viewport } from '../../viewport';
import type { Tutorial } from '../engine';
import { ChallengePanel } from './ChallengePanel';
import { Highlight } from './Highlight';
import { LessonList } from './LessonList';
import { CompletedPanel, StepPanel } from './LessonPanel';
import { placeOf, watchLayout, type ScreenPlace } from './places';

interface LessonLayerProps {
  tutorial: Tutorial;
  session: CoreSession;
  /** Null until the 3D view exists. */
  viewport: Viewport | null;
  /** Whether the list of the lessons is open. */
  isListOpen: boolean;
  onListOpen: (isOpen: boolean) => void;
}

/**
 * Everything that lessons show. It places itself over the 3D view, so it can stand anywhere in the
 * page. While no lesson runs and the list is closed there is nothing to see.
 */
export function LessonLayer(props: LessonLayerProps) {
  const { tutorial, session, viewport, isListOpen, onListOpen } = props;
  const { i18n } = useTranslation();
  const { language, level } = useUi((state) => state.settings);
  const snapshot = useSyncExternalStore(tutorial.subscribe, tutorial.getSnapshot);
  const isEditing = useEditing(session) !== null;
  const { phase } = snapshot;

  useEffect(() => {
    tutorial.attachCamera(viewport);
    return () => {
      tutorial.attachCamera(null);
    };
  }, [tutorial, viewport]);
  useEffect(() => {
    if (phase !== 'running') return;
    const timer = setInterval(tutorial.tick, 1000);
    return () => {
      clearInterval(timer);
    };
  }, [tutorial, phase]);

  useEffect(() => {
    if (!viewport || phase !== 'running') return;
    // Places and the numbers of faces change with the scene.
    const show = () => {
      viewport.setHints(tutorial.viewportHints());
    };
    const stops = [tutorial.subscribe(show), session.subscribe(show)];
    show();
    return () => {
      stops.forEach((stop) => {
        stop();
      });
      viewport.setHints(null);
    };
  }, [tutorial, session, viewport, phase]);
  const hasPanel = phase !== 'idle';
  // Before the view turns to a step below.
  useEffect(() => {
    if (!hasPanel) return;
    viewport?.setCoveredLeft(panelPlace.left + panelPlace.width);
    return () => viewport?.setCoveredLeft(0);
  }, [viewport, hasPanel]);
  const isAlone = phase === 'running' && snapshot.lesson.kind === 'challenge';
  // The parts of a challenge come and go; the view turns only when it begins.
  const step = phase === 'running' ? (isAlone ? snapshot.lesson : snapshot.step).id : null;
  useEffect(() => {
    const hints = step === null ? null : tutorial.viewportHints();
    if (hints?.focus != null) viewport?.focusOnHint(hints);
  }, [tutorial, viewport, step]);

  function start(id: string, from: 'beginning' | 'whereLeft' = 'beginning') {
    onListOpen(false);
    tutorial.start(id, from).catch(reportFatal);
  }

  const shared = { tutorial, language };
  const Panel = isAlone ? ChallengePanel : StepPanel;
  return (
    // The lesson texts do not come from i18next, so the language is said here once more.
    <div lang={i18n.language}>
      {hasPanel && (
        <OverTheView>
          {phase === 'running' ? (
            <Panel
              {...shared}
              running={snapshot}
              onRebuild={() => {
                start(snapshot.lesson.id, 'whereLeft');
              }}
            />
          ) : (
            <CompletedPanel
              {...shared}
              lesson={snapshot.lesson}
              onStart={start}
              onList={() => {
                tutorial.stop();
                onListOpen(true);
              }}
            />
          )}
        </OverTheView>
      )}
      {phase === 'running' && (
        <Highlight targets={snapshot.targets} level={level} isEditing={isEditing} />
      )}
      {isListOpen && (
        <LessonList
          {...shared}
          progress={snapshot.progress}
          onStart={start}
          onClose={() => {
            onListOpen(false);
          }}
        />
      )}
    </div>
  );
}

/** From the left edge of the 3D view. */
const panelPlace = { left: 12, width: 288 };

/** Below the switches at the upper left of the 3D view, where the model rarely is. */
function OverTheView({ children }: { children: React.ReactNode }) {
  const [view, setView] = useState<ScreenPlace | null>(null);
  useEffect(() => {
    function update() {
      const next = placeOf('viewport.canvas');
      setView((old) => (JSON.stringify(old) === JSON.stringify(next) ? old : next));
    }
    const first = requestAnimationFrame(update);
    const stop = watchLayout(update);
    return () => {
      cancelAnimationFrame(first);
      stop();
    };
  }, []);
  if (!view) return null;
  // Room for the switches above and the one for mouse or touchpad below.
  const { left, width } = panelPlace;
  const style = {
    ...{ left: view.left + left, width },
    ...{ top: view.top + 68, maxHeight: view.height - 136 },
  };
  return (
    <div className="fixed z-20 flex flex-col" style={style}>
      {children}
    </div>
  );
}
