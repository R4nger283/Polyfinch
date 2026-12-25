import { useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import type { Falloff } from '../../session';
import { Option, Popover } from '../components/Popover';
import type { Settings } from '../state/settings';
import { useUi } from '../state/store';

/**
 * How high the surroundings come along, from one rim over the selection to the other. These are
 * exactly the curves of the core (`Falloff::at`), which happen to be Bézier curves and a circle.
 */
const curves: Record<Falloff, string> = {
  smooth: 'M2 21C8 21 14 3 20 3S32 21 38 21',
  round: 'M2 21A18 18 0 0 1 38 21',
  linear: 'M2 21L20 3L38 21',
  sharp: 'M2 21Q11 21 20 3Q29 21 38 21',
};
const falloffs = Object.keys(curves) as Falloff[];

function Curve({ falloff, width }: { falloff: Falloff; width: number }) {
  return (
    <svg
      viewBox="0 0 40 24"
      width={width}
      height={(width * 24) / 40}
      fill="none"
      stroke="currentColor"
      strokeWidth={70 / width}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      <path d={curves[falloff]} />
    </svg>
  );
}

/** Whether a soft selection works differently from what the simple mode shows. */
export const hasOwnSoftness = ({ softFalloff, softConnected }: Settings): boolean =>
  softFalloff !== 'smooth' || softConnected;

/** How a soft selection takes its surroundings along. */
export function SoftSettings() {
  const { t } = useTranslation();
  const { softFalloff, softConnected } = useUi((state) => state.settings);
  const changeSettings = useUi((state) => state.changeSettings);
  // Radix says nothing when it disappears while it is open, for example because another file is
  // opened from outside. Without this, it would be open again in the next editing mode.
  useEffect(
    () => () => {
      const { popover, openPopover } = useUi.getState();
      if (popover === 'soft') openPopover(null);
    },
    [],
  );
  return (
    <Popover
      id="soft"
      title={t('softSettings.name')}
      align="left"
      buttonId="soft.settings"
      name={t('softSettings.name')}
      description={t('softSettings.description')}
      button={<Curve falloff={softFalloff} width={28} />}
    >
      <p id="soft-falloff" className="mt-2 text-soft">
        {t('field.falloff')}
      </p>
      <div role="radiogroup" aria-labelledby="soft-falloff" className="mt-1.5 flex gap-1.5">
        {falloffs.map((falloff) => (
          <label
            key={falloff}
            data-chosen={falloff === softFalloff}
            className="choice-card min-w-0 flex-1 items-center gap-1 px-1 text-small data-[chosen=true]:font-semibold"
          >
            <input
              type="radio"
              name="soft.falloff"
              checked={falloff === softFalloff}
              data-tutorial-id={`soft.falloff.${falloff}`}
              onChange={() => {
                changeSettings({ softFalloff: falloff });
              }}
              className="sr-only"
            />
            <Curve falloff={falloff} width={44} />
            {t(`choice.falloff.${falloff}`)}
          </label>
        ))}
      </div>
      <div className="-mx-1 mt-2">
        <Option
          tutorialId="soft.connected"
          name={t('field.connected')}
          note={t('softSettings.connected')}
          checked={softConnected}
          onChange={(checked) => {
            changeSettings({ softConnected: checked });
          }}
        />
      </div>
    </Popover>
  );
}
