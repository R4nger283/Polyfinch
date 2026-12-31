import { Info } from 'lucide-react';
import type { TFunction } from 'i18next';
import { useTranslation } from 'react-i18next';
import type { DragInfo, ViewTool } from '../../viewport';
import { KeyText } from '../components/KeyText';
import { CalculatingNote, JobNote } from '../jobs/JobNote';
import { useCalculating } from '../jobs/useCalculating';
import { holdsUpWindow } from '../jobs/withJob';
import { coreErrorText, fileErrorText } from '../i18n';
import { useUi, type Notice } from '../state/store';
import { TipButtons, TipText } from '../tips/TipNote';
import { tools, type ToolContext } from '../tools/registry';
import { lookWider } from '../tools/finderTools';
import { refineObjects } from '../tools/refining';
import { attempt, runTool } from '../tools/runTool';
import { ToolButton } from '../tools/ToolButton';
import { toolText } from '../tools/toolText';
import { useActiveTool, useEditState, useEditing } from '../tools/useEditing';
import { layOutAnew } from '../unwrap/layOut';
import { useKnife } from '../view/useKnife';
import { useSketch } from '../view/useSketch';
import { KnifeHints } from './KnifeHints';
import { SketchHints } from './SketchHints';

const movements = ['orbit', 'pan', 'zoom'] as const;
const lessonsTool = tools.find(({ id }) => id === 'lessons');
const hintItem = 'whitespace-nowrap';
const hintName = 'mr-2 font-semibold text-ink';

/** Bottom strip: the way into the lessons, and what the hands can do at this moment. */
export function GuideStrip({ context }: { context: ToolContext | null }) {
  const { t } = useTranslation();
  const { navigation, snapping, snapTo, soft } = useUi((state) => state.settings);
  const notice = useUi((state) => state.notice);
  const activeTool = useActiveTool(context?.session) ?? 'select';
  const isEditing = useEditing(context?.session) !== null;
  const edited = useEditState(context?.session);
  const chosenFaces = edited?.kind === 'faces' ? edited.selected : 0;
  /** Not all of them: that would be the whole object. */
  const onlyFaces = chosenFaces > 0 && chosenFaces !== edited?.faces;
  const dragging = useUi((state) => state.dragging);
  const knife = useKnife(context?.viewport);
  const sketch = useSketch(context?.viewport);
  const isSketching = (sketch?.line.length ?? 0) > 0;
  const isDrawing = isSketching || (knife?.places.length ?? 0) > 0;
  const isBusy = dragging !== null || isDrawing;
  // It has time: the answer to what was just done and the keys of a drag are needed right now.
  const job = useUi((state) => state.jobs.find((job) => !holdsUpWindow(job)));
  /** The least important of these: it goes away by itself. */
  const isCalculating = useCalculating(context?.session) && !job && !notice && !isBusy;
  const tip = useUi((state) => ((state.notice ?? job ?? isBusy) ? null : state.tip));
  const isBrushing = activeTool === 'brushSelect' || activeTool === 'paintBrush';
  /** Ctrl does the opposite of what is set. */
  const ctrlHint = (tool: DragInfo['kind']) => {
    if (snapping) return 'free';
    if (tool === 'bisect') return 'straight';
    return snapTo !== 'grid' && (tool === 'move' || tool === 'extrude') ? 'dock' : 'snap';
  };
  return (
    <footer className="slim-strip flex min-h-8 shrink-0 items-center gap-4">
      {lessonsTool && (
        <ToolButton
          tool={lessonsTool}
          {...{ context }}
          side="top"
          iconSize={18}
          className="button flex items-center gap-2"
        />
      )}
      {/* Never hidden: screen readers only announce changes inside an existing status region. */}
      <p
        role="status"
        className="flex items-center gap-2 text-body leading-4 font-medium empty:-ml-4"
      >
        {notice && (
          <>
            <Info size={18} aria-hidden className="shrink-0 text-accent" />
            {noticeText(notice, t)}
            {notice.kind === 'wrongMode' && <SwitchMode context={context} />}
            {notice.kind === 'foundNothing' && notice.wider.length > 0 && (
              <button
                type="button"
                data-tutorial-id="notice.lookWider"
                onClick={() => {
                  attempt(() => {
                    if (context) lookWider(context.session, notice.tool, notice.wider);
                  });
                }}
                className="button"
              >
                {t('notice.lookWider')}
              </button>
            )}
            {notice.kind === 'fewPoints' && (
              <button
                type="button"
                data-tutorial-id="notice.refine"
                onClick={() => {
                  attempt(() => {
                    if (context) void refineObjects(context.session, [notice.object]);
                  });
                }}
                className="button"
              >
                {t('notice.refine')}
              </button>
            )}
            {notice.kind === 'seamsWait' && (
              <button
                type="button"
                data-tutorial-id="notice.layOutAnew"
                onClick={() => {
                  if (context) layOutAnew(context.session, notice.object, notice.layout);
                }}
                className="button"
              >
                {t('notice.layOutAnew')}
              </button>
            )}
          </>
        )}
        {tip && <TipText tip={tip} />}
      </p>
      {tip && <TipButtons {...{ tip, context }} />}
      {job && <JobNote job={job} />}
      {isCalculating && !tip && <CalculatingNote />}
      {!notice && !tip && !job && !isCalculating && (
        <ul aria-label={t('hint.label')} className="flex gap-6 text-small text-soft">
          {isSketching && sketch ? (
            <SketchHints sketch={sketch} className={hintItem} />
          ) : isDrawing && knife ? (
            <KnifeHints knife={knife} className={hintItem} />
          ) : dragging ? (
            dragHints(dragging, isEditing, soft).map((hint) => (
              <li key={hint} className={hintItem}>
                <KeyText text={t(`hint.drag.${hint === 'snap' ? ctrlHint(dragging) : hint}`)} />
              </li>
            ))
          ) : (
            [
              <li key="tool" className={hintItem}>
                <span className={hintName}>{t(`tool.${activeTool}.name`)}</span>
                <KeyText
                  text={t(
                    sketch?.body === 'turned'
                      ? 'hint.sketch.half'
                      : hintOf(activeTool, isEditing, onlyFaces),
                  )}
                />
              </li>,
              ...movements.map((movement) => (
                <li key={movement} className={hintItem}>
                  <span className={hintName}>{t(`nav.${movement}.name`)}</span>
                  <KeyText
                    text={t(
                      // The wheel alone changes the brush then.
                      movement === 'zoom' && navigation === 'mouse' && isBrushing
                        ? 'hint.mouse.zoomWithBrush'
                        : `hint.${navigation}.${movement}`,
                    )}
                  />
                </li>
              )),
            ]
          )}
        </ul>
      )}
    </footer>
  );
}

/** The tools that work with whole objects say "object" there. */
const hintOf = (tool: ViewTool | 'select', isEditing: boolean, onlyFaces: boolean) =>
  isEditing && (tool === 'move' || tool === 'select' || (tool === 'bisect' && onlyFaces))
    ? (`hint.editTool.${tool}` as const)
    : (`hint.tool.${tool}` as const);

/** Does what the notice beside it advises. */
function SwitchMode({ context }: { context: ToolContext | null }) {
  const { t } = useTranslation();
  const isEditing = useEditing(context?.session) !== null;
  const tool = tools.find(({ id }) => id === 'editMode');
  return (
    <button
      type="button"
      data-tutorial-id="notice.switchMode"
      onClick={() => {
        if (context && tool) runTool(tool, context);
      }}
      className="button"
    >
      {t(isEditing ? 'mode.goToObject' : 'mode.goToEdit')}
    </button>
  );
}

/** The keys that mean something while something is being dragged. */
function dragHints(tool: DragInfo['kind'], isEditing: boolean, isSoft: boolean) {
  // Parts have no size of their own: for them the number is a factor.
  const takesUnit = tool !== 'rotate' && !(tool === 'resize' && isEditing);
  const number = takesUnit ? 'length' : 'number';
  if (isEditing && isSoft && (tool === 'move' || tool === 'rotate' || tool === 'resize')) {
    return ['cancel', 'reach', 'fine', 'snap', number] as const;
  }
  switch (tool) {
    case 'move':
      return ['cancel', 'fine', 'snap', 'axis', number] as const;
    case 'cutLoop':
      return ['cancel', 'fine', 'snap', 'cuts'] as const;
    case 'bisect':
      return ['cancel', 'snap'] as const;
    case 'weld':
      return ['cancel'] as const;
    case 'slide':
      return ['cancel', 'fine', 'snap', 'percent'] as const;
    case 'place':
      return ['cancel', 'turn', 'snap', 'degrees'] as const;
    default:
      return ['cancel', 'fine', 'snap', number] as const;
  }
}

function noticeText(notice: Notice, t: TFunction): string {
  switch (notice.kind) {
    case 'coreError':
      return coreErrorText(t, notice.error);
    case 'platformError':
      return fileErrorText(t, notice.code);
    case 'saved':
    case 'imported':
    case 'pictureAdded':
    case 'coveredWith':
    case 'editingEnded':
    case 'exported':
    case 'shapeKept':
    case 'shapeDamaged':
    case 'materialKept':
    case 'materialDamaged':
      return t(`notice.${notice.kind}`, { name: notice.name });
    case 'exportedWith':
      return t('notice.exportedWith', { name: notice.name, materials: notice.materials });
    case 'wrongMode':
      return t(`notice.wrongMode.${notice.needed}`, { name: toolText(t, notice.tool, 'name') });
    case 'copied':
      return t('notice.copied', { count: notice.count });
    case 'updateReady':
      return t(notice.byHand ? 'notice.updateByHand' : 'update.ready', { version: notice.version });
    case 'updateMissed':
      return t(notice.noPassword ? 'notice.updateNoPassword' : 'notice.updateMissed', {
        version: notice.version,
      });
    case 'cleaned':
      return t(`notice.cleaned.${notice.tool}`, { count: notice.count });
    case 'foundNothing':
      return t(`notice.foundNothing.${notice.tool}`);
    default:
      return t(`notice.${notice.kind}`);
  }
}
