import { useTranslation } from 'react-i18next';
import type { Command, CoreSession, ObjectInfo } from '../../session';
import { FieldsAbout, TextField, ValueField } from '../components/ValueField';
import type { TextKey } from '../i18n';
import {
  degrees,
  formatLength,
  formatNumber,
  lengthIn,
  pickLengthUnit,
  type Quantity,
} from '../i18n/numbers';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import { ToolGroup } from '../tools/ToolGroup';
import { PaintSection } from '../color/PaintSection';
import { AlignButtons } from './AlignButtons';
import { materialsOf } from '../color/materials';
import { AttachField } from './AttachField';
import { Effects } from './Effects';
import { objectName } from './objectName';
import { ObjectRole } from './ObjectRole';
import { ObjectText } from './ObjectText';
import { PictureLook } from './PictureLook';
import { SharedShape } from './SharedShape';
import type { GroupNode } from './tree';
import { useRoom } from './useRoom';

type Vector = [number, number, number];
const axes = [0, 1, 2] as const;
const letters = ['X', 'Y', 'Z'] as const;
const sides = ['object.width', 'object.depth', 'object.height'] as const;

/** Name, place, rotation and real size of one object, all of them editable. */
export function ObjectProperties({
  session,
  context,
  object,
}: {
  session: CoreSession;
  context: ToolContext | null;
  object: ObjectInfo;
}) {
  const { t } = useTranslation();
  const { language, level, lengthUnit } = useUi((state) => state.settings);
  const isAttaching = useUi((state) => state.isAttaching);
  // One unit for place and size, so that they can be compared at a glance.
  const length = lengthIn(pickLengthUnit(Math.max(...object.size), lengthUnit), language);
  const execute = (command: Command) => {
    session.execute(command);
  };
  const { id, image, text } = object;
  const shown = objectName(t, object.name);
  const counts = [
    { key: 'object.points', value: object.pointCount },
    { key: 'object.faces', value: object.faceCount },
    { key: 'object.triangles', value: object.triangleCount },
  ] as const;

  return (
    <FieldsAbout value={id}>
      <article aria-label={shown} className="flex flex-col gap-2.5">
        <TextField
          label={t('object.name')}
          shown={shown}
          onEnter={(name) => {
            execute({ name: 'object.rename', params: { object: id, text: name } });
          }}
          tutorialId="object.name"
          className="font-medium"
        />
        <ObjectRole {...{ object }} />
        {text && (
          <ObjectText key={`text.${String(id)}`} {...{ session, text, length }} object={id} />
        )}
        <Vector3
          id="size"
          title={t('object.size')}
          quantity={length}
          value={object.size}
          names={sides}
          isFixed={(axis) => object.size[axis] === 0}
          onChange={(size) => {
            execute({ name: 'object.setSize', params: { object: id, size } });
          }}
        />
        {image && (
          <>
            <p className="-mt-1.5 text-small text-soft">{t('picture.proportions')}</p>
            <PictureLook {...{ session, context }} object={id} look={image.look} />
          </>
        )}
        {!image && (
          <PaintSection
            {...{ session, context }}
            materials={materialsOf([object])}
            objects={[id]}
          />
        )}
        <Vector3
          id="position"
          title={t('object.position')}
          quantity={length}
          value={object.transform.position}
          onChange={(position) => {
            execute({ name: 'object.setPosition', params: { object: id, position } });
          }}
        />
        <Vector3
          id="rotation"
          title={t('object.rotation')}
          quantity={degrees(language)}
          value={object.degrees}
          onChange={(turned) => {
            execute({ name: 'object.setRotation', params: { object: id, degrees: turned } });
          }}
        />
        {!image && <Effects key={id} {...{ session, context, object }} />}
        {(level === 'advanced' || isAttaching || object.follows !== null) && (
          <AttachField session={session} selected={[object]} />
        )}
        {!image && (
          <>
            <ToolGroup title={t('object.surface')} group="surface" context={context} />
            <ToolGroup title={t('object.origin')} group="origin" context={context} />
          </>
        )}
        {level === 'advanced' && !image && (
          <ToolGroup title={t('object.transform')} group="transform" context={context} />
        )}
        <SharedShape {...{ session, context }} selected={[object]} />
        {level === 'advanced' && (
          <dl className="facts border-t border-line pt-3" aria-label={t('object.details')}>
            {counts.map(({ key, value }) => (
              <div key={key}>
                <dt>{t(key)}</dt>
                <dd>{formatNumber(value, language)}</dd>
              </div>
            ))}
          </dl>
        )}
      </article>
    </FieldsAbout>
  );
}

interface Vector3Props {
  /** Middle part of the tutorial ids, e.g. `object.size.x`. */
  id: 'size' | 'position' | 'rotation';
  title: string;
  quantity: Quantity;
  value: Vector;
  /** Instead of X, Y, Z. */
  names?: readonly TextKey[];
  /** A flat object has no height that could be stretched. */
  isFixed?: (axis: 0 | 1 | 2) => boolean;
  onChange: (value: Vector) => void;
}

function Vector3({ id, title, quantity, value, names, isFixed, onChange }: Vector3Props) {
  const { t } = useTranslation();
  return (
    <section aria-label={title}>
      <h4 aria-hidden className="text-small font-semibold text-soft">
        {title} ({quantity.unit})
      </h4>
      <div className="mt-1 grid grid-cols-3 gap-1.5">
        {axes.map((axis) => {
          const key = names?.[axis];
          const name = key ? t(key) : letters[axis];
          return (
            <div key={axis} className={key ? 'min-w-0' : 'field-with-letter'}>
              <span aria-hidden className="text-small text-soft">
                {name}
              </span>
              {isFixed?.(axis) ? (
                <span className="field block text-soft">{quantity.format(value[axis])}</span>
              ) : (
                <ValueField
                  label={`${title}: ${name}`}
                  value={value[axis]}
                  quantity={quantity}
                  onChange={(next) => {
                    const changed: Vector = [...value];
                    changed[axis] = next;
                    onChange(changed);
                  }}
                  tutorialId={`object.${id}.${letters[axis].toLowerCase()}`}
                />
              )}
            </div>
          );
        })}
      </div>
    </section>
  );
}

/** Several objects at once: how many, and how much room they take together. */
export function SelectionSummary({
  session,
  context,
  objects,
  group: whole,
}: {
  session: CoreSession;
  context: ToolContext | null;
  objects: readonly ObjectInfo[];
  /** If the objects are exactly one group. */
  group: GroupNode | null;
}) {
  const { t } = useTranslation();
  const { language, level, lengthUnit } = useUi((state) => state.settings);
  const isAttaching = useUi((state) => state.isAttaching);
  const group = whole?.group;
  const painted = objects.filter(({ image }) => !image);
  const room = useRoom(session, objects);
  const unit = pickLengthUnit(Math.max(...room), lengthUnit);
  return (
    <div className="flex flex-col gap-2.5">
      {group && (
        <FieldsAbout value={group.id}>
          <TextField
            label={t('object.groupName')}
            shown={objectName(t, group.name)}
            onEnter={(text) => {
              session.execute({ name: 'group.rename', params: { group: group.id, text } });
            }}
            tutorialId="group.name"
            className="font-medium"
          />
        </FieldsAbout>
      )}
      <h3 className="font-medium">{t('object.selectedCount', { count: objects.length })}</h3>
      <dl className="facts" aria-label={t('object.sizeTogether')}>
        {axes.map((axis) => (
          <div key={axis}>
            <dt>{t(sides[axis])}</dt>
            <dd>{formatLength(room[axis], language, unit)}</dd>
          </div>
        ))}
      </dl>
      {objects.some(({ role }) => role === 'hole') && objects.some(({ hole }) => !hole) && (
        <p data-tutorial-id="object.role" className="text-small text-soft">
          {t('object.role.amongOthers')}
        </p>
      )}
      {painted.length > 0 && (
        <PaintSection
          {...{ session, context }}
          materials={materialsOf(painted)}
          objects={painted.map(({ id }) => id)}
        />
      )}
      <AlignButtons session={session} objects={objects.map(({ id }) => id)} />
      {painted.length > 0 && (
        <ToolGroup title={t('effect.title')} group="effects" context={context} />
      )}
      {(level === 'advanced' || isAttaching) && (
        <AttachField session={session} selected={objects} />
      )}
      <ToolGroup title={t('object.together')} group="together" context={context} />
      {level === 'advanced' && (
        <ToolGroup title={t('object.transform')} group="transform" context={context} />
      )}
      <SharedShape {...{ session, context }} selected={objects} />
      <p className="text-soft">{t('object.selectOne')}</p>
    </div>
  );
}
