import { Trash2 } from 'lucide-react';
import { useId, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import type {
  Command,
  CoreSession,
  LookChange,
  MaterialInfo,
  MaterialLook,
  Paint,
  Pattern,
} from '../../session';
import { Hint } from '../components/Hint';
import { TextField } from '../components/ValueField';
import { percent } from '../i18n/numbers';
import { SlidingValue } from '../scene/SlidingValue';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import { attempt } from '../tools/runTool';
import { hasAlready, materialName, readyOne } from './materials';
import { changeOf, readyMaterials } from './readyMaterials';
import { patternPicture, readyPatterns } from './readyPatterns';
import { samplePicture } from './samples';
import { showMaterials } from './showMaterials';
import { PaintButton, PaintHeading, ReadyPaints, usePointed, useSteady } from './Swatch';

interface MaterialSectionProps {
  session: CoreSession;
  context: ToolContext | null;
  /** How each of the selected things looks; null for those that are plain. */
  looks: readonly (MaterialLook | null)[];
  /** The material that all of them have, if there is one. */
  only: MaterialInfo | null;
  /** The ready pattern that all of them show, if there is one. */
  pattern: Pattern | null;
  /** Gives the selected things another look in some way. */
  change: (change: LookChange) => Command;
  /** Makes them of a ready material. */
  become: (look: LookChange) => Command;
  /** Paints them with something whose picture may take a while. `name` is what it is called. */
  onPaint: (paint: Paint, name: string) => void;
  /** Whether that means everything that has this material. */
  isEverywhere: boolean;
  onEverywhere: (isEverywhere: boolean) => void;
}

const sliders = [
  { id: 'metallic', max: 1, most: 1, usual: 0 },
  { id: 'roughness', max: 1, most: 1, usual: 0.5 },
  { id: 'transparency', max: 1, most: 1, usual: 0 },
  // Up to a lamp; what goes further than the slider can be typed.
  { id: 'glow', max: 3, most: 100, usual: 0 },
] as const;

/** What the selected things are made of: a ready material, and for whoever wants it its numbers. */
export function MaterialSection(props: MaterialSectionProps) {
  const { session, context, looks, only, pattern, change, become, onPaint } = props;
  const { t } = useTranslation();
  const isAdvanced = useUi((state) => state.settings.level) === 'advanced';
  const language = useUi((state) => state.settings.language);
  const [first] = looks.filter((look) => look !== null);
  const ready = first && readyOne(first);
  const isAll = ready && looks.every((look) => look && hasAlready(look, changeOf(ready)));
  const known = pattern ?? (isAll ? ready.key : null);
  const shown = known && t(`material.${known}`);
  const [pointed, follow] = usePointed();
  const all = useMemo(
    () => [
      ...readyMaterials.map((material) => ({
        id: material.key,
        name: t(`material.${material.key}`),
        tutorialId: `material.${material.key}`,
        paint: { change: changeOf(material) },
        sample: { picture: samplePicture(material.key) },
      })),
      ...readyPatterns.map((it) => ({
        id: it,
        name: t(`material.${it}`),
        tutorialId: `material.${it}`,
        paint: { pattern: it },
        sample: { picture: patternPicture(it) },
      })),
    ],
    [t],
  );
  const press = useSteady((id: string) => {
    showMaterials();
    const chosen = readyPatterns.find((it) => it === id);
    // Pressed again it gets back its own colours and its real size.
    if (chosen) onPaint({ pattern: chosen }, t(`material.${chosen}`));
    const material = readyMaterials.find(({ key }) => key === id);
    // They have it already; perhaps it could not be seen.
    if (!material || (isAll && ready.key === id)) return;
    attempt(() => {
      session.execute(become(changeOf(material)));
    });
  });
  return (
    <section aria-label={t('materials.title')} className="flex flex-col gap-2">
      <PaintHeading title={t('materials.title')} named={pointed ?? shown} />
      <ReadyPaints
        isMaterial
        {...{ context }}
        label={t('materials.readyOnes')}
        paints={all}
        chosen={known}
        onPress={press}
        onPoint={follow}
      />
      {!isAdvanced && <p className="text-small text-soft">{t('materials.pullHelp')}</p>}
      {isAdvanced && (
        <>
          {sliders.map(({ id, max, most, usual }) => {
            const value = first?.[id] ?? usual;
            return (
              <SlidingValue
                key={id}
                {...{ session, value }}
                label={t(`materials.${id}`)}
                quantity={percent(language)}
                range={{ min: 0, max: Math.max(max, Math.ceil(value)), step: 0.01 }}
                set={(next) => {
                  showMaterials();
                  return change({ [id]: Math.min(Math.max(next, 0), most) });
                }}
                tutorialId={`materials.${id}`}
              />
            );
          })}
          {only && <SharedMaterial {...props} material={only} />}
        </>
      )}
    </section>
  );
}

/** A material as a thing of its own, that others can have too. */
function SharedMaterial(props: MaterialSectionProps & { material: MaterialInfo }) {
  const { session, material, isEverywhere, onEverywhere } = props;
  const { t } = useTranslation();
  const label = t('materials.name');
  return (
    <>
      <div className="flex items-center justify-between gap-3">
        <span aria-hidden className="text-soft">
          {label}
        </span>
        <span className="w-36 shrink-0">
          <TextField
            {...{ label }}
            shown={materialName(t, material)}
            onEnter={(text) => {
              const params = { material: material.id, text };
              session.execute({ name: 'material.rename', params });
            }}
            tutorialId="materials.name"
          />
        </span>
      </div>
      {material.objects > 1 && (
        <label className="flex min-h-8 cursor-pointer items-center gap-2">
          <input
            type="checkbox"
            checked={isEverywhere}
            data-tutorial-id="materials.everywhere"
            onChange={({ target }) => {
              onEverywhere(target.checked);
            }}
            className="size-4 shrink-0 cursor-pointer accent-accent"
          />
          {t('materials.everywhere', { objects: material.objects })}
        </label>
      )}
    </>
  );
}

interface MaterialListProps {
  session: CoreSession;
  context: ToolContext | null;
  known: readonly MaterialInfo[];
  /** The one that all selected things have, if there is one. */
  only: MaterialInfo | null;
  onPress: (material: MaterialInfo) => void;
  /** The round piece that shows its colour. */
  dot: (material: MaterialInfo) => React.ReactNode;
}

/** All materials of the model with their names, to paint with and to throw away. */
export function MaterialList(props: MaterialListProps) {
  const { session, context, known, only, onPress, dot } = props;
  const { t } = useTranslation();
  const title = useId();
  return (
    <div className="flex flex-col gap-1">
      <span id={title} className="text-soft">
        {t('materials.inModel')}
      </span>
      <ul aria-labelledby={title} className="flex max-h-42 flex-col overflow-y-auto">
        {known.map((material) => {
          const name = materialName(t, material);
          return (
            <li key={material.id} className="flex">
              <PaintButton
                {...{ name, context }}
                help={t('materials.usedBy', { count: material.objects })}
                helpSide="left"
                isOn={only?.id === material.id}
                paint={{ material: material.id }}
                tutorialId={`materials.inModel.${String(material.id)}`}
                onPress={() => {
                  onPress(material);
                }}
                className="material-row"
              >
                {dot(material)}
                <span className="truncate">{name}</span>
              </PaintButton>
              <Hint
                title={t('materials.remove', { name })}
                description={t('materials.removeHelp')}
                side="left"
              >
                <button
                  type="button"
                  aria-label={t('materials.remove', { name })}
                  data-tutorial-id={`materials.remove.${String(material.id)}`}
                  onClick={() => {
                    attempt(() => {
                      const params = { material: material.id };
                      session.execute({ name: 'material.remove', params });
                    });
                  }}
                  className="icon-button size-8 shrink-0"
                >
                  <Trash2 size={16} aria-hidden />
                </button>
              </Hint>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
