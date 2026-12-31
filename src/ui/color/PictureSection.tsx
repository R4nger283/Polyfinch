import { ImageOff } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type {
  Command,
  CoreSession,
  LookChange,
  MaterialLook,
  ObjectId,
  TextureAdjustment,
} from '../../session';
import { degrees, lengthIn, percent, pickLengthUnit } from '../i18n/numbers';
import { SlidingValue } from '../scene/SlidingValue';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import { attempt } from '../tools/runTool';
import { ToolGroup } from '../tools/ToolGroup';
import { MapRows } from './MapRows';
import { PaintHeading } from './Swatch';

interface PictureSectionProps {
  session: CoreSession;
  context: ToolContext | null;
  /** How each of the selected things looks; null for those that are plain. */
  looks: readonly (MaterialLook | null)[];
  /** One of the ready patterns: it has no middle, so it is not moved where it begins. */
  isPattern: boolean;
  /** The selected objects; without them the parts of the edited one are meant. */
  objects?: readonly ObjectId[];
  /** Gives the selected things another look in some way. */
  change: (change: LookChange) => Command;
}

interface Reach {
  /** The longest side of what is painted. It stays the same while the picture is made larger. */
  reach: number;
  /** One picture for the whole surface: it is measured in shares of itself, not in metres. */
  isSquare: boolean;
}

function reachOf(session: CoreSession, objects?: readonly ObjectId[]): Reach {
  const edited = session.editInfo()?.object;
  const isMeant = (id: ObjectId) => objects?.includes(id) ?? id === edited;
  const meant = session.objects().filter(({ id }) => isMeant(id));
  const isSquare = meant.length > 0 && meant.every(({ layout }) => layout === 'square');
  const longest = Math.max(...meant.flatMap(({ size }) => size), 0) || 1;
  return { reach: isSquare ? 1 : longest, isSquare };
}

const DEGREE = Math.PI / 180;
/** The core has a smallest size as well; a slider should not get that far. */
const SMALLEST_PART = 0.01;

/** The picture on the selected things: how large it is there, and how it lies. */
export function PictureSection(props: PictureSectionProps) {
  const { session, context, looks, isPattern, objects, change } = props;
  const { t } = useTranslation();
  const isAdvanced = useUi((state) => state.settings.level) === 'advanced';
  const { language, lengthUnit } = useUi((state) => state.settings);
  const texture = looks.find((look) => look?.texture)?.texture;
  const adjust = (adjustment: TextureAdjustment) => change({ texture: { adjust: adjustment } });
  const { reach, isSquare } = reachOf(session, objects);
  const unit = pickLengthUnit(reach, lengthUnit);
  const measure = (canBeZero: boolean) =>
    isSquare ? percent(language, canBeZero) : lengthIn(unit, language, canBeZero);
  const step = 10 ** Math.floor(Math.log10(reach) - 2);
  // Its middle is meant: that of the square is not where the places begin.
  const middle = isSquare && !isPattern ? 0.5 : 0;
  const [placeX, placeY] = texture?.shift ?? [middle, middle];
  const [shiftX, shiftY] = [placeX - middle, placeY - middle];
  const shiftTo = (x: number, y: number) => adjust({ shift: [x + middle, y + middle] });
  return (
    <section aria-label={t('texture.title')} className="flex flex-col gap-2">
      <PaintHeading title={t('texture.title')} named={null} />
      <ToolGroup title={null} group="picture" context={context} />
      {!texture && <p className="text-small text-soft">{t('texture.help')}</p>}
      {texture && (
        <>
          <SlidingValue
            {...{ session }}
            label={t('texture.width')}
            value={texture.size[0]}
            quantity={measure(false)}
            range={{
              min: reach * SMALLEST_PART,
              max: Math.max(2 * reach, texture.size[0]),
              step,
            }}
            set={(width) => adjust({ width })}
            tutorialId="texture.width"
          />
          <SlidingValue
            {...{ session }}
            label={t('texture.turn')}
            value={texture.turn / DEGREE}
            quantity={degrees(language)}
            range={{ min: -180, max: 180, step: 1 }}
            set={(turn) => adjust({ turn: turn * DEGREE })}
            tutorialId="texture.turn"
          />
          {isAdvanced && (
            <>
              <SlidingValue
                {...{ session }}
                label={t('texture.shiftX')}
                value={shiftX}
                quantity={measure(true)}
                range={{ min: -reach, max: reach, step }}
                set={(next) => shiftTo(next, shiftY)}
                tutorialId="texture.shiftX"
              />
              <SlidingValue
                {...{ session }}
                label={t('texture.shiftY')}
                value={shiftY}
                quantity={measure(true)}
                range={{ min: -reach, max: reach, step }}
                set={(next) => shiftTo(shiftX, next)}
                tutorialId="texture.shiftY"
              />
            </>
          )}
        </>
      )}
      {isAdvanced && context && <MapRows {...{ context, maps: texture?.maps, change }} />}
      {texture && (
        <button
          type="button"
          data-tutorial-id="texture.remove"
          onClick={() => {
            attempt(() => {
              session.execute(change({ texture: 'remove' }));
            });
          }}
          className="button flex items-center justify-center gap-2"
        >
          <ImageOff size={16} aria-hidden />
          {t('texture.remove')}
        </button>
      )}
    </section>
  );
}
