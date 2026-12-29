import type { TFunction } from 'i18next';
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import type { CoreSession } from '../../session';
import {
  createViewport,
  isAreaTool,
  type Loss,
  type ScreenBox,
  type Viewport,
} from '../../viewport';
import { reportFatal } from '../errors/report';
import { showProblem } from '../errors/showProblem';
import { Segments } from '../components/Choices';
import { ValueField } from '../components/ValueField';
import { lengthIn, metresPer, pickLengthUnit, pixels, typedUnit } from '../i18n/numbers';
import { BrushSelectIcon } from '../icons';
import { fittingBrush } from '../state/settings';
import { softSelection } from '../state/settings';
import { useUi } from '../state/store';
import { useSessionValue } from '../scene/useSessionValue';
import { exposeTestHook } from '../testHook';
import { SketchIcon, SnapIcon, SoftIcon } from '../icons';
import { fitReach, tools, type ToolContext, type ToolDefinition } from '../tools/registry';
import { ToolButton } from '../tools/ToolButton';
import { useActiveTool, useEditState, useEditing } from '../tools/useEditing';
import { AlignHandles } from './AlignHandles';
import { CutLine } from './CutLine';
import { DragLabel } from './DragLabel';
import { followPointer } from './followPointer';
import { FrameChoices } from './FrameChoices';
import { toolFrames } from './frameOffers';
import { KnifeLine } from './KnifeLine';
import { MeasureLine } from './MeasureLine';
import { PictureLost } from './PictureLost';
import { RoundMenu } from './RoundMenu';
import { SceneStatistics } from './SceneStatistics';
import { SoftSettings, hasOwnSoftness } from './SoftSettings';
import { SelectionArea } from './SelectionArea';
import { SketchBack, SketchLine } from './SketchLine';
import { ViewControls } from './ViewControls';
import { ViewSettings, hasOwnView } from './ViewSettings';

/** The view cube and the buttons below it, with their distance from the edge. */
const coveredWidth = 186;

interface ViewportPaneProps {
  session: CoreSession;
  viewport: Viewport | null;
  context: ToolContext | null;
  /** Called with the new 3D view, and with null when it is gone. */
  onViewport: (viewport: Viewport | null) => void;
}

export function ViewportPane({ session, viewport, context, onViewport }: ViewportPaneProps) {
  const { t } = useTranslation();
  const settings = useUi((state) => state.settings);
  const { theme, navigation, snapping, snapTo, lengthUnit } = settings;
  const { soft, softRadius, softFalloff, softConnected } = settings;
  const { showGrid, showAxes, showDirections, showStatistics } = settings;
  const { brushSize } = settings;
  const { level, moveAxes, rotateAround, rotateAxes, resizeAround, resizeAxes } = settings;
  const activeTool = useActiveTool(session);
  const shading = useUi((state) => state.shading);
  const flatView = useUi((state) => state.flatView);
  const sketchBody = useUi((state) => state.sketchBody);
  const [loss, setLoss] = useState<Loss | null>(null);

  // A ref callback, not an effect: it ties the viewport to its canvas. In development StrictMode
  // runs it twice on the same canvas, which `Viewport.dispose` allows for.
  const attach = useCallback(
    (canvas: HTMLCanvasElement | null) => {
      if (!canvas) return;
      let created: Viewport;
      try {
        const { navigation: initial } = useUi.getState().settings;
        created = createViewport({
          ...{ canvas, session, navigation: initial, coveredWidth },
          onProblem: showProblem,
          onReach(radius) {
            useUi.getState().changeSettings({ softRadius: radius });
          },
          onBrushSize(size) {
            useUi.getState().changeSettings({ brushSize: size });
          },
          onHint(kind) {
            useUi.getState().notify({ kind });
          },
          onToolLeft() {
            useUi.getState().activateTool('move');
          },
          onLoss: setLoss,
          onAnchor(object) {
            useUi.getState().chooseAnchor(object);
          },
        });
      } catch (error) {
        reportFatal(error);
        return;
      }
      onViewport(created);
      const hideTestHook = exposeTestHook(session, created);
      return () => {
        hideTestHook();
        onViewport(null);
        created.dispose();
      };
    },
    [session, onViewport],
  );

  // The theme is already on <html> here: the store's subscriber in start.tsx runs before React.
  useEffect(() => {
    viewport?.refreshTheme();
  }, [viewport, theme]);
  useEffect(() => {
    viewport?.setNavigation(navigation);
  }, [viewport, navigation]);
  // Before the tool: with that the view turns to where the shape will be drawn.
  useEffect(() => {
    viewport?.setSketchBody(sketchBody);
  }, [viewport, sketchBody]);
  useEffect(() => {
    viewport?.setTool(activeTool);
  }, [viewport, activeTool]);
  const alignAnchor = useUi((state) => state.alignAnchor);
  useEffect(() => {
    viewport?.setAnchor(alignAnchor);
  }, [viewport, alignAnchor]);
  useEffect(() => {
    viewport?.setSnapping(snapping, snapTo);
  }, [viewport, snapping, snapTo]);
  // The soft selection may be on already, with a reach from an object of another size.
  const edited = useEditState(session)?.object ?? null;
  useEffect(() => {
    if (soft && edited !== null) fitReach(session);
  }, [session, soft, edited]);
  useEffect(() => {
    viewport?.setSoft(softSelection({ soft, softRadius, softFalloff, softConnected }));
  }, [viewport, soft, softRadius, softFalloff, softConnected]);
  useEffect(() => {
    viewport?.setExtras({ grid: showGrid, axes: showAxes, directions: showDirections });
  }, [viewport, showGrid, showAxes, showDirections]);
  const isForPrinting = useUi((state) => state.isForPrinting);
  const showsPlate = useUi((state) => state.isCheckingPrint) || isForPrinting;
  const [plateWidth, plateDepth] = settings.printPlate;
  useEffect(() => {
    viewport?.setPlate(showsPlate ? [plateWidth, plateDepth] : null);
  }, [viewport, showsPlate, plateWidth, plateDepth]);
  // After the plate is there, so that all of it is seen.
  useEffect(() => {
    if (isForPrinting) viewport?.showAll();
  }, [viewport, isForPrinting]);
  useEffect(() => {
    viewport?.setBrushSize(brushSize);
  }, [viewport, brushSize]);
  useEffect(() => {
    const resize = { resizeAround, resizeAxes };
    viewport?.setFrames(toolFrames({ level, moveAxes, rotateAround, rotateAxes, ...resize }));
  }, [viewport, level, moveAxes, rotateAround, rotateAxes, resizeAround, resizeAxes]);
  useEffect(() => {
    viewport?.setTypedLength(metresPer(typedUnit(lengthUnit)));
  }, [viewport, lengthUnit]);
  useEffect(() => {
    viewport?.setShading(shading);
  }, [viewport, shading]);
  useEffect(() => {
    viewport?.setFlat(flatView);
  }, [viewport, flatView]);

  return (
    <main className="relative min-w-0 grow overflow-hidden rounded-xl bg-(--viewport-bg)">
      <canvas
        ref={attach}
        role="img"
        aria-label={t('viewport.label')}
        data-tutorial-id="viewport.canvas"
        className="absolute inset-0 size-full touch-none"
      />
      {loss && <PictureLost loss={loss} />}
      {/* Below the buttons, because it runs across the whole view. */}
      {viewport && <CutLine viewport={viewport} />}
      {viewport && <SketchBack viewport={viewport} />}
      {viewport && <SelectionArea viewport={viewport} />}
      {viewport && <AlignHandles session={session} viewport={viewport} />}
      <ViewChips session={session} context={context} />
      {showStatistics && <SceneStatistics session={session} />}
      {viewport && <SelectionBox viewport={viewport} />}
      {viewport && <ViewControls viewport={viewport} context={context} />}
      {viewport && <DragLabel viewport={viewport} />}
      {viewport && <MeasureLine viewport={viewport} />}
      {context && <RoundMenu context={context} />}
      {viewport && <KnifeLine viewport={viewport} />}
      {viewport && <SketchLine viewport={viewport} />}
    </main>
  );
}

const countHidden = (session: CoreSession) =>
  session.objects().filter(({ visible }) => !visible).length;

/**
 * Everything that changes what is seen or done until it is switched off again (rule 9). First the
 * switches, which always fit into one row; then what comes and goes.
 */
function ViewChips({ session, context }: { session: CoreSession; context: ToolContext | null }) {
  const { t } = useTranslation();
  const hidden = useSessionValue(session, countHidden);
  const { level, snapping, soft } = useUi((state) => state.settings);
  const activeTool = useActiveTool(session);
  // The search gives them to beginners as well, who must then find the way back.
  const hasWays = isAreaTool(activeTool) || (activeTool === null && level === 'advanced');
  const mode = useEditing(session) === null ? 'object' : 'edit';
  // Whoever has changed something there must find the way back, also in the simple mode.
  const isForAll = useUi(({ popover, settings }) => popover === 'view' || hasOwnView(settings));
  const isUsable = (tool: ToolDefinition) =>
    (!tool.mode || tool.mode === mode) &&
    (level === 'advanced' ||
      tool.level === 'basic' ||
      tool.group === 'selectWay' ||
      (tool.id === 'viewSettings' && isForAll));
  const groups = (['aid', 'view', 'selectWay', 'hidden'] as const).map((group) =>
    tools.filter((tool) => tool.group === group && isUsable(tool)),
  );
  const isShown = ([first]: typeof tools) =>
    first && (first.group !== 'hidden' || hidden > 0) && (first.group !== 'selectWay' || hasWays);
  return (
    <div className="pointer-events-none absolute top-2 right-47 left-2 @container">
      <div className="view-chips flex flex-wrap gap-1.5">
        {groups.filter(isShown).map((group) => (
          <Chip key={group[0]?.group}>
            {group.map((tool) =>
              tool.id === 'viewSettings' ? (
                <ViewSettings key={tool.id} tool={tool} />
              ) : (
                <ToolButton
                  key={tool.id}
                  tool={tool}
                  context={context}
                  iconSize={18}
                  side="bottom"
                  className="overlay-button"
                  // While something is edited there are three more switches beside them.
                  namedWithRoom={mode === 'edit' && tool.group === 'view'}
                  text={
                    tool.group === 'hidden'
                      ? t('object.hiddenCount', { count: hidden })
                      : shortName(t, tool)
                  }
                />
              ),
            )}
          </Chip>
        ))}
        {snapping && (
          <Chip>
            <SnapIcon size={18} aria-hidden className="only-with-room ml-1.5" />
            <SnapChoice />
          </Chip>
        )}
        {soft && mode === 'edit' && <SoftChip />}
        {activeTool === 'brushSelect' && <BrushSize />}
        {activeTool === 'sketch' && <SketchChoice />}
        <FrameChoices session={session} />
      </div>
    </div>
  );
}

const Chip = ({ children }: { children: ReactNode }) => (
  <div className="overlay pointer-events-auto relative flex items-center gap-1">{children}</div>
);

/** How a soft selection works; the simple mode only asks how far it reaches. */
function SoftChip() {
  const isAdvanced = useUi(({ settings }) => settings.level === 'advanced');
  const isOwn = useUi(({ settings }) => hasOwnSoftness(settings));
  return (
    <Chip>
      {isAdvanced || isOwn ? (
        <SoftSettings />
      ) : (
        <SoftIcon size={18} aria-hidden className="ml-1.5" />
      )}
      <SoftReach />
    </Chip>
  );
}

/** "Lasso" and "Brush": that they select is clear beside each other. */
function shortName(t: TFunction, { id }: ToolDefinition) {
  return id === 'lassoSelect' || id === 'brushSelect' ? t(`tool.${id}.short`) : undefined;
}

/** What things snap to; only while they do. */
function SnapChoice() {
  const { t } = useTranslation();
  const { snapTo } = useUi((state) => state.settings);
  return (
    <div role="radiogroup" aria-label={t('snapTo.label')}>
      <Segments
        tutorialId="snapTo"
        value={snapTo}
        choices={(['grid', 'corner', 'edge', 'face'] as const).map((value) => ({
          value,
          text: t(`snapTo.${value}`),
        }))}
        onChange={(value) => {
          useUi.getState().changeSettings({ snapTo: value });
        }}
      />
    </div>
  );
}

/** What the line becomes that is being drawn; only while the pencil is in the hand. */
function SketchChoice() {
  const { t } = useTranslation();
  const sketchBody = useUi((state) => state.sketchBody);
  return (
    <Chip>
      <SketchIcon size={18} aria-hidden className="ml-1.5" />
      <div role="radiogroup" aria-label={t('sketchBody.label')}>
        <Segments
          tutorialId="sketchBody"
          value={sketchBody}
          choices={(['thick', 'turned'] as const).map((value) => ({
            value,
            text: t(`sketchBody.${value}`),
          }))}
          onChange={(value) => {
            useUi.getState().chooseSketchBody(value);
          }}
        />
      </div>
    </Chip>
  );
}

/** How far a soft selection reaches; only while there is one. */
function SoftReach() {
  const { t } = useTranslation();
  const { softRadius, lengthUnit, language } = useUi((state) => state.settings);
  return (
    <div className="w-36">
      <ValueField
        steppers
        label={t('field.reach')}
        value={softRadius}
        quantity={lengthIn(pickLengthUnit(softRadius, lengthUnit), language)}
        onChange={(radius) => {
          useUi.getState().changeSettings({ softRadius: Math.min(Math.max(radius, 0.001), 1000) });
        }}
        tutorialId="soft.reach"
      />
    </div>
  );
}

/**
 * How wide the brush is that selects; only while it is in the hand. In a box of its own: a wider
 * one could wrap into the next row, away from the pointer that has just chosen the brush.
 */
function BrushSize() {
  const { t } = useTranslation();
  const { brushSize, language } = useUi((state) => state.settings);
  return (
    <Chip>
      <BrushSelectIcon size={18} aria-hidden className="ml-1.5" />
      <div className="w-36">
        <ValueField
          steppers
          label={t('field.brushSize')}
          value={brushSize}
          quantity={pixels(language)}
          onChange={(size) => {
            useUi.getState().changeSettings({ brushSize: fittingBrush(size) });
          }}
          tutorialId="brush.size"
        />
      </div>
    </Chip>
  );
}

/**
 * The dashed rectangle while objects are being selected with a drag. Not by way of a state: React
 * would draw it one frame later than the pointer has moved.
 */
function SelectionBox({ viewport }: { viewport: Viewport }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const follower = followPointer((box: ScreenBox) => {
      for (const [side, length] of Object.entries(box)) {
        ref.current?.style.setProperty(side, `${length}px`);
      }
    });
    const stop = viewport.subscribeSelectionBox((box) => {
      const { current: element } = ref;
      if (!element) return;
      if (box) follower.move(box);
      else follower.end();
      element.hidden = box === null;
    });
    return () => {
      stop();
      follower.end();
    };
  }, [viewport]);
  return <div ref={ref} hidden aria-hidden className="selection-box" />;
}
