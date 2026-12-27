import { memo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { Command, CoreSession, LookChange, MaterialId, ObjectId, Paint } from '../../session';
import { useSessionValue } from '../scene/useSessionValue';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import { attempt } from '../tools/runTool';
import { ToolGroup } from '../tools/ToolGroup';
import { ColorPicker } from './ColorPicker';
import { changed, otherColors } from './materials';
import { MaterialList, MaterialSection } from './MaterialSection';
import { readyColors } from './readyColors';
import { ColorDot, PaintButton, PaintHeading, usePointed } from './Swatch';

interface PaintSectionProps {
  session: CoreSession;
  context: ToolContext | null;
  /** What the selected things are painted with, each material once; null is plain. */
  materials: readonly (MaterialId | null)[];
  /** What is painted; without it the selected faces of the edited object. */
  objects?: readonly ObjectId[];
}

function isSameList<T>(last: readonly T[] = [], now: readonly T[] = []): boolean {
  return last.length === now.length && now.every((it, index) => it === last[index]);
}

/** Of new paint, as the core has it. */
const NEW_COLOR = '#cccccc';
const readMaterials = (session: CoreSession) => session.materials();

/**
 * What the selected things look like: their colour, and what they are made of. It has dozens of
 * buttons, and what is around it is drawn again with each step of a drag.
 */
export const PaintSection = memo(
  PaintParts,
  (last, now) =>
    last.session === now.session &&
    last.context === now.context &&
    isSameList(last.materials, now.materials) &&
    isSameList(last.objects, now.objects),
);

function PaintParts({ session, context, materials, objects }: PaintSectionProps) {
  const { t } = useTranslation();
  const known = useSessionValue(session, readMaterials);
  const isMixing = useUi((state) => state.isMixing);
  const isAdvanced = useUi((state) => state.settings.level) === 'advanced';
  const [pointed, follow] = usePointed();
  const [other, followOther] = usePointed();
  const others = isAdvanced ? [] : otherColors(known);
  /** The colour when somebody began to mix; null between two movements. */
  const before = useRef<string | null>(null);
  /** Changes of this one reach everything that has it. Another one begins without that. */
  const [everywhere, setEverywhere] = useState<MaterialId | null>(null);
  const infos = materials.map((id) => known.find((it) => it.id === id) ?? null);
  const looks = infos.map((info) => info?.look ?? null);
  /** Null when they are plain, or do not all have the same one. */
  const only = infos.length === 1 ? (infos[0] ?? null) : null;
  const isPlain = looks.every((look) => look === null);
  const color = looks.find((look) => look !== null)?.color ?? NEW_COLOR;
  const isEverywhere = isAdvanced && only !== null && only.objects > 1 && everywhere === only.id;

  const paint = (next: Paint): Command =>
    objects
      ? { name: 'object.setMaterial', params: { objects: [...objects], paint: next } }
      : { name: 'mesh.setMaterial', params: { paint: next } };
  // Somebody gave it a name, and nothing else has it: it is this one that becomes different.
  const isTheirs =
    objects !== undefined && only?.name.custom != null && only.objects === objects.length;
  /** What is not mentioned stays: gold that becomes red is still metal. */
  const change = (next: LookChange): Command =>
    only && (isEverywhere || isTheirs)
      ? { name: 'material.set', params: { material: only.id, look: changed(only.look, next) } }
      : paint({ change: next });
  const execute = (command: Command) => {
    attempt(() => {
      session.execute(command);
    });
  };
  return (
    <>
      <section aria-label={t('color.title')} className="flex flex-col gap-2">
        <PaintHeading title={t('color.title')} named={pointed} />
        <div role="group" aria-label={t('color.readyOnes')} className="grid grid-cols-8">
          <PaintButton
            {...{ context }}
            name={t('color.plain')}
            help={t('color.plainHelp')}
            isOn={isPlain}
            paint="plain"
            tutorialId="color.plain"
            onPress={() => {
              execute(paint('plain'));
            }}
            className="swatch"
          >
            <ColorDot color={null} />
          </PaintButton>
          {readyColors.map(({ id, color: ready }) => (
            <PaintButton
              key={id}
              {...{ context }}
              name={t(`color.ready.${id}`)}
              isOn={looks.every((look) => look?.color === ready)}
              paint={{ change: { color: ready } }}
              tutorialId={`color.ready.${id}`}
              onPress={() => {
                execute(change({ color: ready }));
              }}
              onPoint={follow(t(`color.ready.${id}`))}
              className="swatch"
            >
              <ColorDot color={ready} />
            </PaintButton>
          ))}
        </div>
        <ToolGroup title={null} group="color" context={context} />
        {isMixing && (
          <ColorPicker
            color={color}
            onSlide={(next) => {
              before.current ??= color;
              attempt(() => {
                // Back where it was there is nothing to do.
                if (before.current === next) session.cancel();
                else session.preview(change({ color: next }));
              });
            }}
            onSettle={() => {
              before.current = null;
              attempt(() => {
                session.commit();
              });
            }}
            onCancel={() => {
              before.current = null;
              attempt(() => {
                session.cancel();
              });
            }}
          />
        )}
      </section>
      <MaterialSection
        {...{ session, context, looks, only, change, isEverywhere }}
        // Something else, unless it is said to be the same one everywhere.
        become={isEverywhere ? change : (look) => paint({ change: look })}
        onEverywhere={(isOn) => {
          setEverywhere(isOn && only ? only.id : null);
        }}
      />
      {/* Last, because it grows while a colour is mixed: the mixer has to stay under the mouse. */}
      {known.length > 0 && isAdvanced && (
        <MaterialList
          {...{ session, context, known, only }}
          onPress={({ id }) => {
            execute(paint({ material: id }));
          }}
          dot={({ look }) => <ColorDot color={look.color} />}
        />
      )}
      {others.length > 0 && (
        <section aria-label={t('color.inModel')} className="flex flex-col gap-2">
          <PaintHeading title={t('color.inModel')} named={other} />
          <div className="grid max-h-26 grid-cols-8 overflow-y-auto">
            {others.map((it) => (
              <PaintButton
                key={it}
                {...{ context }}
                name={it}
                isOn={looks.every((look) => look?.color === it)}
                paint={{ change: { color: it } }}
                tutorialId={`color.inModel.${it}`}
                onPress={() => {
                  execute(change({ color: it }));
                }}
                onPoint={followOther(it)}
                className="swatch"
              >
                <ColorDot color={it} />
              </PaintButton>
            ))}
          </div>
        </section>
      )}
    </>
  );
}
