import { Maximize, X } from 'lucide-react';
import { useEffect, useId, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import type { CoreSession, FlatInfo } from '../../session';
import { Hint } from '../components/Hint';
import { UnwrapIcon } from '../icons';
import { steady } from '../scene/steady';
import { useSessionValue } from '../scene/useSessionValue';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import { ToolGroup } from '../tools/ToolGroup';
import { createFlatEditor, type FlatEditor } from './flatEditor';
import { flatShapes } from './flatShapes';

type LayoutInfo = Pick<FlatInfo, 'layout' | 'pieces'> & { byHand: boolean };

/** Not anew with every step of a drag: that moves pieces, but does not make more of them. */
const layoutInfo = steady<LayoutInfo | null>(
  (session: CoreSession) => {
    const info = flatShapes(session)?.info;
    if (!info) return null;
    const { layout, pieces } = info;
    return { layout, pieces, byHand: session.editInfo()?.laid?.byHand ?? false };
  },
  (last, now) =>
    last?.layout === now?.layout && last?.pieces === now?.pieces && last?.byHand === now?.byHand,
);

/** The surface of the edited object laid out flat over its picture, where it can be moved. */
export function UnwrapPanel({ context }: { context: ToolContext }) {
  const { session } = context;
  const { t } = useTranslation();
  const title = useId();
  const canvas = useRef<HTMLCanvasElement>(null);
  const editor = useRef<FlatEditor>(null);
  const theme = useUi((state) => state.settings.theme);
  const info = useSessionValue(session, layoutInfo);
  const hasPlaces = info !== null && info.layout !== null;
  useEffect(() => {
    if (!canvas.current || !hasPlaces) return;
    const made = createFlatEditor(canvas.current, session);
    editor.current = made;
    return () => {
      editor.current = null;
      made.dispose();
    };
  }, [session, hasPlaces]);
  useEffect(() => {
    editor.current?.redraw();
  }, [theme]);
  const close = () => {
    useUi.getState().openUnwrap(false);
  };
  return (
    <section
      aria-labelledby={title}
      data-tutorial-id="panel.unwrap"
      className="rounded-xl bg-panel"
    >
      <div className="flex items-center gap-2 pr-1 pl-3">
        <UnwrapIcon size={18} aria-hidden className="shrink-0 text-soft" />
        <h2 id={title} className="flex min-h-10 grow items-center text-body font-semibold">
          {t('tool.unwrapPanel.name')}
        </h2>
        {hasPlaces && (
          <Hint title={t('unwrap.showAll')}>
            <button
              type="button"
              aria-label={t('unwrap.showAll')}
              data-tutorial-id="unwrap.showAll"
              onClick={() => editor.current?.showAll()}
              className="icon-button"
            >
              <Maximize size={18} aria-hidden />
            </button>
          </Hint>
        )}
        <Hint title={t('unwrap.close')}>
          <button
            type="button"
            aria-label={t('unwrap.close')}
            data-tutorial-id="unwrap.close"
            onClick={close}
            className="icon-button"
          >
            <X size={18} aria-hidden />
          </button>
        </Hint>
      </div>
      <div className="flex flex-col gap-2 px-3 pb-3 text-body">
        {hasPlaces && (
          <canvas
            ref={canvas}
            tabIndex={0}
            role="application"
            aria-label={t('unwrap.canvas')}
            data-tutorial-id="unwrap.canvas"
            className="unwrap-canvas"
          />
        )}
        <p data-tutorial-id="unwrap.state" className="text-small text-soft">
          {info?.layout
            ? t(`unwrap.${info.byHand ? 'placed' : info.layout}`, { count: info.pieces })
            : t('unwrap.none')}
        </p>
        {hasPlaces && <p className="text-small text-soft">{t('unwrap.help')}</p>}
        <ToolGroup title={null} group="unwrap" context={context} />
      </div>
    </section>
  );
}
