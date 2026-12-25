import { useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Hint } from '../components/Hint';
import type { TextKey } from '../i18n';
import { useUi } from '../state/store';

const arrowSteps: Partial<Record<string, readonly [dx: number, dy: number]>> = {
  ArrowLeft: [-24, 0],
  ArrowRight: [24, 0],
  ArrowUp: [0, -24],
  ArrowDown: [0, 24],
};
/** Hands shake a little while clicking; less movement than this was not a drag. */
const clickSlack = 3;

interface DragButtonProps {
  tutorialId: string;
  nameKey: TextKey;
  descriptionKey: TextKey;
  icon: ReactNode;
  /** Movement in CSS pixels, from dragging or from the arrow keys. */
  onDrag: (dx: number, dy: number) => void;
}

/** Press and drag: moving around the view for people without a middle mouse button. */
export function DragButton({ tutorialId, nameKey, descriptionKey, icon, onDrag }: DragButtonProps) {
  const { t } = useTranslation();
  const notify = useUi((state) => state.notify);
  const [dragging, setDragging] = useState(false);
  const last = useRef({ x: 0, y: 0, travelled: 0 });

  function start(event: PointerEvent<HTMLButtonElement>) {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    last.current = { x: event.clientX, y: event.clientY, travelled: 0 };
    setDragging(true);
  }

  function move(event: PointerEvent<HTMLButtonElement>) {
    if (!dragging) return;
    const { x, y, travelled } = last.current;
    const [dx, dy] = [event.clientX - x, event.clientY - y];
    if (dx === 0 && dy === 0) return;
    last.current = {
      x: event.clientX,
      y: event.clientY,
      travelled: travelled + Math.abs(dx) + Math.abs(dy),
    };
    onDrag(dx, dy);
  }

  function pressKey(event: KeyboardEvent) {
    const step = arrowSteps[event.key];
    if (!step) return;
    event.preventDefault();
    onDrag(...step);
  }

  return (
    <Hint
      title={t(nameKey)}
      description={t(descriptionKey)}
      note={t('nav.holdAndDrag')}
      side="left"
      taught={[tutorialId]}
    >
      <button
        type="button"
        data-tutorial-id={tutorialId}
        data-dragging={dragging}
        onPointerDown={start}
        onPointerMove={move}
        // Also fires when the window loses focus or the pointer is taken away, unlike pointerup.
        onLostPointerCapture={() => {
          setDragging(false);
        }}
        onKeyDown={pressKey}
        onClick={(event) => {
          // detail 0 is Enter or Space. A plain click does nothing here, so say what does.
          if (event.detail === 0 || last.current.travelled <= clickSlack) {
            notify({ kind: 'holdAndDrag' });
          }
        }}
        className="overlay-button cursor-grab touch-none data-[dragging=true]:cursor-grabbing data-[dragging=true]:bg-accent data-[dragging=true]:text-on-accent"
      >
        {icon}
        {t(nameKey)}
      </button>
    </Hint>
  );
}
