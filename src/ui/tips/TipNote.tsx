import { Lightbulb, X } from 'lucide-react';
import type { TFunction } from 'i18next';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useUi } from '../state/store';
import { tools, type ToolContext } from '../tools/registry';
import { runTool } from '../tools/runTool';
import { toolText } from '../tools/toolText';
import type { Tip } from './rules';

/** Nobody has to do anything about a tip. While the pointer is on its buttons it waits. */
const SHOWN_MS = 25_000;

/** The sentence. It belongs into the status region, so that screen readers say it politely. */
export function TipText({ tip }: { tip: Tip }) {
  const { t } = useTranslation();
  const about = tools.find(({ id }) => id === tip.about);
  const name = about ? toolText(t, about, 'name') : '';
  return (
    <>
      <Lightbulb size={18} aria-hidden className="shrink-0 text-accent" />
      {/* Two lines fit into the strip, so that the 3D view above keeps its size. */}
      <span data-tutorial-id={`tip.${tip.id}`} className="text-small leading-4">
        {t(`tip.text.${tip.text}`, { name, length: tip.length })}
      </span>
    </>
  );
}

/** What can be done about it: the tool that solves it, never again, or not now. */
export function TipButtons({ tip, context }: { tip: Tip; context: ToolContext | null }) {
  const { t } = useTranslation();
  const { closeTip, changeSettings, notify } = useUi.getState();
  const [isHeld, setHeld] = useState(false);
  const solve = tools.find(({ id }) => id === tip.solve);

  useEffect(() => {
    if (isHeld) return;
    const timer = setTimeout(closeTip, SHOWN_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [tip, isHeld, closeTip]);

  return (
    <div
      role="group"
      aria-label={t('tip.label')}
      onPointerEnter={() => {
        setHeld(true);
      }}
      onPointerLeave={() => {
        setHeld(false);
      }}
      onFocus={() => {
        setHeld(true);
      }}
      onBlur={() => {
        setHeld(false);
      }}
      className="ml-auto flex shrink-0 items-center gap-1"
    >
      {solve && (
        <button
          type="button"
          data-tutorial-id="tip.solve"
          onClick={() => {
            closeTip();
            if (context) runTool(solve, context);
          }}
          className="button mr-1 flex items-center gap-2 px-3"
        >
          <solve.icon size={18} aria-hidden />
          {solveText(t, solve.id) ?? toolText(t, solve, 'name')}
        </button>
      )}
      <button
        type="button"
        data-tutorial-id="tip.never"
        onClick={() => {
          const { quietTips } = useUi.getState().settings;
          changeSettings({ quietTips: [...quietTips, tip.id] });
          closeTip();
          notify({ kind: 'tipIsOff' });
        }}
        className="min-h-8 rounded-lg px-2 text-small whitespace-nowrap text-soft hover:bg-raised hover:text-ink"
      >
        {t('tip.never')}
      </button>
      <button
        type="button"
        aria-label={t('tip.close')}
        data-tutorial-id="tip.close"
        onClick={closeTip}
        className="icon-button text-soft"
      >
        <X size={18} aria-hidden />
      </button>
    </div>
  );
}

/** For tools whose name does not say what they would do here. */
function solveText(t: TFunction, tool: string): string | null {
  if (tool === 'editMode') return t('mode.goToEdit');
  return tool === 'snap' || tool === 'soft' ? t(`tip.solve.${tool}`) : null;
}
