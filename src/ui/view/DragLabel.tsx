import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { DragInfo, Viewport } from '../../viewport';
import {
  formatLength,
  formatNumber,
  formatPercent,
  pickLengthUnit,
  typedUnit,
} from '../i18n/numbers';
import type { Settings } from '../state/settings';
import { useUi } from '../state/store';
import { Lines } from './LineParts';

const letters = ['X', 'Y', 'Z'] as const;

/** The real measure beside the pointer while something is being dragged. */
export function DragLabel({ viewport }: { viewport: Viewport }) {
  const [drag, setDrag] = useState<DragInfo | null>(null);
  const settings = useUi((state) => state.settings);
  const { t } = useTranslation();
  useEffect(
    () =>
      viewport.subscribeDrag((next) => {
        setDrag(next);
        useUi.getState().setDragging(next?.kind ?? null);
      }),
    [viewport],
  );
  if (!drag) return null;
  return (
    <>
      {drag.dock && (
        <Lines data-tutorial-id="viewport.dock" className="dock-mark">
          <circle cx={drag.dock.x} cy={drag.dock.y} r={7} />
          <circle cx={drag.dock.x} cy={drag.dock.y} r={7} />
        </Lines>
      )}
      <output
        data-tutorial-id="viewport.measure"
        className="drag-label empty:hidden"
        // Stops before the right and the lower edge, where it would be cut off.
        style={{
          left: `min(${String(drag.x)}px, 100% - 17rem)`,
          top: `min(${String(drag.y)}px, 100% - 4rem)`,
        }}
      >
        {measures(drag, settings).map(({ axis, text }) => (
          <span key={`${axis ?? ''} ${text}`}>
            {axis !== null && (
              <>
                <b>{letters[axis]}</b>{' '}
              </>
            )}
            {text}
          </span>
        ))}
        {drag.reach !== null && (
          <span className="text-soft">
            {t('field.reach')}{' '}
            {formatLength(
              drag.reach,
              settings.language,
              pickLengthUnit(drag.reach, settings.lengthUnit),
            )}
          </span>
        )}
        {drag.kind === 'bisect' && drag.onlyFaces && (
          <span className="text-soft">{t('hint.onlySelectedFaces')}</span>
        )}
        {drag.kind === 'place' && drag.isCentered && (
          <span className="text-soft">{t('hint.inTheMiddle')}</span>
        )}
      </output>
    </>
  );
}

interface Measure {
  axis: 0 | 1 | 2 | null;
  text: string;
}

export function measures(
  drag: DragInfo,
  { language, lengthUnit }: Pick<Settings, 'language' | 'lengthUnit'>,
): Measure[] {
  const { typed } = drag;
  // A unit that was typed, also half of one, is already there.
  const typedText = typed?.includes(' ') ? typed : `${typed ?? ''} ${typedUnit(lengthUnit)}`;
  const single = (length: number): Measure[] => {
    const unit = pickLengthUnit(Math.abs(length), lengthUnit);
    return [{ axis: null, text: typed ? typedText : formatLength(length, language, unit) }];
  };
  switch (drag.kind) {
    case 'move': {
      const { axis: locked } = drag;
      // Along the axes that the arrows show.
      const offset = drag.own ?? drag.offset;
      const unit = pickLengthUnit(Math.max(...offset.map(Math.abs)), lengthUnit);
      return ([0, 1, 2] as const)
        .filter((axis) => (locked === null ? axis !== 2 || offset[2] !== 0 : axis === locked))
        .map((axis) => ({
          axis,
          text: typed ? typedText : formatLength(offset[axis], language, unit),
        }));
    }
    case 'rotate': {
      const degrees = (drag.angle * 180) / Math.PI;
      return [{ axis: drag.axis, text: `${typed ?? formatNumber(degrees, language, 1)}°` }];
    }
    case 'resize': {
      const { axis, factor, size } = drag;
      if (!size) return [{ axis, text: `× ${typed ?? formatNumber(factor, language)}` }];
      if (typed) return [{ axis, text: typedText }];
      const unit = pickLengthUnit(Math.max(...size), lengthUnit);
      const text = (side: 0 | 1 | 2) => formatLength(size[side], language, unit);
      if (axis !== null) return [{ axis, text: text(axis) }];
      return ([0, 1, 2] as const).map((side) => ({ axis: side, text: text(side) }));
    }
    case 'extrude':
      return single(drag.distance);
    case 'inset':
      return single(drag.thickness);
    case 'bevel':
      return single(drag.width);
    case 'slide':
      return [{ axis: null, text: formatPercent(drag.amount, language, typed) }];
    case 'bisect': {
      const degrees = (drag.steepness * 180) / Math.PI;
      return [{ axis: null, text: `${formatNumber(degrees, language, 0)}°` }];
    }
    case 'cutLoop': {
      const { cuts, slide } = drag;
      const count = { axis: null, text: `× ${typed ?? formatNumber(cuts, language)}` };
      return slide === 0 ? [count] : [count, { axis: null, text: formatPercent(slide, language) }];
    }
    case 'place': {
      if (typed === null && drag.degrees === 0) return [];
      return [{ axis: null, text: `${typed ?? formatNumber(drag.degrees, language, 0)}°` }];
    }
    case 'weld':
      return []; // The line and the ring around the target say it all.
  }
}
