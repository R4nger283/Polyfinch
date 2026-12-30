import { Eraser } from 'lucide-react';
import { useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { ColorPicker } from '../color/ColorPicker';
import { readyColors } from '../color/readyColors';
import { ColorDot, PaintHeading, usePointed } from '../color/Swatch';
import { Hint } from '../components/Hint';
import { Popover, useClosedWithButton } from '../components/Popover';
import { ValueField } from '../components/ValueField';
import { percent } from '../i18n/numbers';
import { useUi } from '../state/store';
import { BrushSize } from './BrushSize';
import { Chip } from './Chip';

/** What the painting brush does; only while it is in the hand. */
export function PaintBrushChip() {
  const { t } = useTranslation();
  const { isErasing, brushStrength } = useUi((state) => state.paintBrush);
  const { level, language } = useUi((state) => state.settings);
  const changeBrush = useUi((state) => state.changeBrush);
  return (
    <Chip>
      <BrushColor />
      <Hint title={t('paintBrush.eraser')} description={t('paintBrush.eraserHelp')} side="bottom">
        <button
          type="button"
          aria-label={t('paintBrush.eraser')}
          aria-pressed={isErasing}
          data-tutorial-id="paintBrush.eraser"
          onClick={() => {
            changeBrush({ isErasing: !isErasing });
          }}
          className="overlay-button"
        >
          <Eraser size={18} aria-hidden />
        </button>
      </Hint>
      <BrushSize />
      {/* Whoever has changed it must find the way back, also in the simple mode. */}
      {(level === 'advanced' || brushStrength < 1) && (
        <div className="w-32">
          <ValueField
            steppers
            label={t('field.strength')}
            value={brushStrength}
            quantity={percent(language)}
            onChange={(strength) => {
              changeBrush({ brushStrength: Math.min(Math.max(strength, 0.01), 1) });
            }}
            tutorialId="paintBrush.strength"
          />
        </div>
      )}
    </Chip>
  );
}

/** With which colour. It is not that of the object: a brush is for the second one. */
function BrushColor() {
  const { t } = useTranslation();
  const color = useUi((state) => state.paintBrush.brushColor);
  const changeBrush = useUi((state) => state.changeBrush);
  const [pointed, follow] = usePointed();
  /** When somebody began to mix; null between two movements. */
  const before = useRef<string | null>(null);
  // The tool can be left with a key while the window is open.
  useClosedWithButton('brushColor');
  // Who chooses a colour wants to paint with it.
  const choose = (brushColor: string) => {
    changeBrush({ brushColor, isErasing: false });
  };
  return (
    <Popover
      id="brushColor"
      title={t('paintBrush.color')}
      align="left"
      buttonId="paintBrush.color"
      name={t('paintBrush.color')}
      description={t('paintBrush.colorHelp')}
      button={<ColorDot color={color} />}
    >
      <div className="mt-2 flex flex-col gap-2">
        <PaintHeading title={t('color.readyOnes')} named={pointed} />
        <div role="group" aria-label={t('color.readyOnes')} className="grid grid-cols-8">
          {readyColors.map(({ id, color: ready }) => {
            const name = t(`color.ready.${id}`);
            return (
              <button
                key={id}
                type="button"
                aria-label={name}
                aria-pressed={ready === color}
                data-tutorial-id={`paintBrush.ready.${id}`}
                onClick={() => {
                  choose(ready);
                }}
                onPointerEnter={() => {
                  follow(name, true);
                }}
                onPointerLeave={() => {
                  follow(name, false);
                }}
                onFocus={() => {
                  follow(name, true);
                }}
                onBlur={() => {
                  follow(name, false);
                }}
                className="swatch"
              >
                <ColorDot color={ready} />
              </button>
            );
          })}
        </div>
        <ColorPicker
          color={color}
          onSlide={(next) => {
            before.current ??= color;
            choose(next);
          }}
          onSettle={() => {
            before.current = null;
          }}
          onCancel={() => {
            if (before.current) choose(before.current);
            before.current = null;
          }}
        />
      </div>
    </Popover>
  );
}
