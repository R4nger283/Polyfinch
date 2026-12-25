import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { useTranslation } from 'react-i18next';
import type { Viewport, ViewSide } from '../../viewport';
import { Hint } from '../components/Hint';
import { cubeTurn, faceTransform, hiddenSides, viewSides } from './cube';

export function ViewCube({ viewport }: { viewport: Viewport }) {
  const { t } = useTranslation();
  const stage = useRef<HTMLDivElement>(null);
  const [hidden, setHidden] = useState<readonly ViewSide[]>([]);

  useEffect(
    () =>
      viewport.subscribeCamera((camera) => {
        // The turn goes straight to the element; React only renders when a face changes places.
        stage.current?.style.setProperty('--cube-turn', cubeTurn(camera));
        const next = hiddenSides(camera);
        setHidden((current) => (current.join() === next.join() ? current : next));
      }),
    [viewport],
  );

  return (
    <Hint
      title={t('view.label')}
      description={t('view.description')}
      side="left"
      taught={viewSides.map((side) => `view.${side}`)}
    >
      <div ref={stage} role="group" aria-label={t('view.label')} className="cube-stage">
        {/* The cube itself. It also shows the narrow sides whose buttons wait below. */}
        {viewSides.map((side) => (
          <div key={side} style={{ transform: faceTransform(side) }} className="cube-face" />
        ))}
        {/* One button per side for good, so that keyboard focus survives a change of place. */}
        {viewSides.map((side) => {
          const slot = hidden.indexOf(side);
          const slotStyle = { '--column': slot % 3, '--row': Math.floor(slot / 3) };
          return (
            <button
              key={side}
              type="button"
              data-tutorial-id={`view.${side}`}
              onClick={() => {
                viewport.viewFrom(side);
              }}
              style={slot < 0 ? { transform: faceTransform(side) } : (slotStyle as CSSProperties)}
              className={slot < 0 ? 'cube-face cube-button' : 'cube-slot'}
            >
              {t(`view.${side}`)}
            </button>
          );
        })}
      </div>
    </Hint>
  );
}
