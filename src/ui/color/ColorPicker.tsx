import { useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import { useTranslation } from 'react-i18next';
import { Slider } from '../components/Slider';
import { TextField } from '../components/ValueField';
import { formatNumber, formatPercent } from '../i18n/numbers';
import { useUi } from '../state/store';
import { colorOf, readColor, shadeOf, type Shade } from './shades';

interface Handlers {
  /** Let go; only after a change. */
  onSettle: () => void;
  /** Esc: as if nothing had been touched. Only after a change. */
  onCancel: () => void;
}

interface ColorPickerProps extends Handlers {
  /** Like `#d0342c`. */
  color: string;
  /** Many times while something is dragged or an arrow key is held down. */
  onSlide: (color: string) => void;
}

const HUES = { min: 0, max: 360, step: 1 };

/** Any colour: the square mixes one of the rainbow below it with white and black. */
export function ColorPicker({ color, onSlide, ...handlers }: ColorPickerProps) {
  const { t } = useTranslation();
  const language = useUi((state) => state.settings.language);
  /** The colour alone does not say everything: no grey knows its hue, and black knows nothing. */
  const [mixed, setMixed] = useState(() => shadeOf(color));
  const shade = colorOf(mixed) === color ? mixed : shadeOf(color);
  const mix = (next: Shade) => {
    setMixed(next);
    onSlide(colorOf(next));
  };
  return (
    <div className="flex flex-col gap-2">
      <Mixer {...{ shade, ...handlers }} onMix={mix} />
      <Slider
        label={t('color.hue')}
        value={Math.round(shade.hue)}
        text={`${formatNumber(shade.hue, language, 0)}°`}
        range={HUES}
        tutorialId="color.hue"
        className="hue-slider"
        onSlide={(hue) => {
          mix({ ...shade, hue });
        }}
        {...handlers}
      />
      <div className="flex items-center justify-between gap-3">
        <span aria-hidden className="text-soft">
          {t('color.code')}
        </span>
        <TextField
          label={t('color.code')}
          shown={color}
          onEnter={(text) => {
            const typed = readColor(text);
            // Anything else leaves the colour as it is, and the field shows it again.
            if (!typed || typed === color) return;
            onSlide(typed);
            handlers.onSettle();
          }}
          tutorialId="color.code"
          className="w-28"
        />
      </div>
    </div>
  );
}

interface MixerProps extends Handlers {
  shade: Shade;
  onMix: (shade: Shade) => void;
}

const ARROWS: Partial<Record<string, readonly [number, number]>> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, 1],
  ArrowDown: [0, -1],
};
/** How far an arrow key goes, and with Shift. */
const [STEP, FAR] = [0.02, 0.1];
const within = (share: number) => Math.min(Math.max(share, 0), 1);

/** One movement is one step, like that of a `Slider`. */
function Mixer({ shade, onMix, onSettle, onCancel }: MixerProps) {
  const { t } = useTranslation();
  const language = useUi((state) => state.settings.language);
  const state = useRef({ isMixing: false, isGivenUp: false });
  const { hue, strength, brightness } = shade;

  const mix = (nextStrength: number, nextBrightness: number) => {
    state.current.isMixing = true;
    onMix({ hue, strength: within(nextStrength), brightness: within(nextBrightness) });
  };
  const end = (finish: () => void) => {
    if (!state.current.isMixing) return;
    state.current.isMixing = false;
    finish();
  };
  const settle = () => {
    state.current.isGivenUp = false;
    end(onSettle);
  };
  function onPointer(event: PointerEvent<HTMLDivElement>) {
    if (state.current.isGivenUp) return;
    const { left, top, width, height } = event.currentTarget.getBoundingClientRect();
    mix((event.clientX - left) / width, 1 - (event.clientY - top) / height);
  }
  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === 'Escape' && state.current.isMixing) {
      // It means this movement and nothing else that Esc ends.
      event.stopPropagation();
      // The button may still be down.
      state.current.isGivenUp = event.currentTarget.dataset.held === 'true';
      end(onCancel);
      return;
    }
    const way = ARROWS[event.key];
    if (!way || event.ctrlKey || event.altKey) return;
    event.preventDefault();
    const far = event.shiftKey ? FAR : STEP;
    mix(strength + way[0] * far, brightness + way[1] * far);
  }
  return (
    <div
      role="slider"
      tabIndex={0}
      aria-label={t('color.mix')}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(100 * brightness)}
      aria-valuetext={t('color.mixed', {
        strength: formatPercent(strength, language),
        brightness: formatPercent(brightness, language),
      })}
      data-tutorial-id="color.mix"
      className="color-mixer"
      style={{ backgroundColor: `hsl(${String(hue)} 100% 50%)` }}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        event.currentTarget.dataset.held = 'true';
        onPointer(event);
      }}
      onPointerMove={(event) => {
        if (event.currentTarget.dataset.held === 'true') onPointer(event);
      }}
      onLostPointerCapture={(event) => {
        event.currentTarget.dataset.held = 'false';
        settle();
      }}
      onKeyDown={onKeyDown}
      onKeyUp={(event) => {
        if (event.key !== 'Escape' && event.key !== 'Shift') settle();
      }}
      onBlur={settle}
    >
      <span
        aria-hidden
        className="color-mixer-mark"
        style={{
          left: `${String(100 * strength)}%`,
          bottom: `${String(100 * brightness)}%`,
          backgroundColor: colorOf(shade),
        }}
      />
    </div>
  );
}
