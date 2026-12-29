import { ImageOff, ImagePlus } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { Command, LookChange, MapKind, Maps } from '../../session';
import { Hint } from '../components/Hint';
import type { ToolContext } from '../tools/registry';
import { attempt } from '../tools/runTool';
import { putChosenPicture } from './chosenPicture';

interface MapRowsProps {
  context: ToolContext;
  /** Those that are there. */
  maps: Maps | undefined;
  /** Gives the selected things another look in some way. */
  change: (change: LookChange) => Command;
}

const kinds = ['roughness', 'metallic', 'bumps', 'glow'] as const satisfies readonly MapKind[];

/** The pictures that say how rough, metallic, bumpy or bright each place of a surface is. */
export function MapRows({ context, maps, change }: MapRowsProps) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-1">
      <p className="text-small text-soft">{t('texture.maps')}</p>
      {kinds.map((kind) => {
        const map = t(`texture.map.${kind}`);
        const isThere = maps?.[kind] !== undefined;
        const choose = t(isThere ? 'texture.changeMap' : 'texture.addMap', { map });
        const remove = t('texture.removeMap', { map });
        return (
          <div key={kind} className="flex items-center justify-between gap-2">
            <span className={isThere ? undefined : 'text-soft'}>{map}</span>
            <span className="flex gap-1">
              {isThere && (
                <Hint title={remove}>
                  <button
                    type="button"
                    aria-label={remove}
                    data-tutorial-id={`texture.map.${kind}.remove`}
                    onClick={() => {
                      attempt(() => {
                        context.session.execute(change({ texture: { removeMap: kind } }));
                      });
                    }}
                    className="icon-button"
                  >
                    <ImageOff size={16} aria-hidden />
                  </button>
                </Hint>
              )}
              <Hint title={choose}>
                <button
                  type="button"
                  aria-label={choose}
                  data-tutorial-id={`texture.map.${kind}`}
                  onClick={() => {
                    void putChosenPicture(context, kind);
                  }}
                  className="icon-button"
                >
                  <ImagePlus size={16} aria-hidden />
                </button>
              </Hint>
            </span>
          </div>
        );
      })}
    </div>
  );
}
