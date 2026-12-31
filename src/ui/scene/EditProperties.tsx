import { useTranslation } from 'react-i18next';
import type { CoreSession, EditInfo, ObjectInfo } from '../../session';
import { formatLength, formatNumber, pickLengthUnit } from '../i18n/numbers';
import { useUi } from '../state/store';
import { tools, type ToolContext } from '../tools/registry';
import { ToolButton } from '../tools/ToolButton';
import { ToolGroup } from '../tools/ToolGroup';
import { PaintSection } from '../color/PaintSection';
import { objectName } from './objectName';
import { SharedShape } from './SharedShape';

const holeFinder = tools.find(({ id }) => id === 'findOpenEdges');

interface EditPropertiesProps {
  session: CoreSession;
  edited: EditInfo;
  object: ObjectInfo;
  context: ToolContext | null;
}

/** What is selected of the object that is being edited, and what else can be done with it. */
export function EditProperties({ session, edited, object, context }: EditPropertiesProps) {
  const { t } = useTranslation();
  const { language, level, lengthUnit } = useUi((state) => state.settings);
  const { kind, selected, openEdges, sharpEdges, seamEdges, boundsMin, boundsMax } = edited;
  const room = boundsMin && boundsMax?.map((max, axis) => max - (boundsMin[axis] ?? 0));
  const unit = pickLengthUnit(Math.max(...(room ?? [0])), lengthUnit);
  const counts = [
    { key: 'object.points', value: edited.points },
    { key: 'object.edges', value: edited.edges },
    { key: 'object.faces', value: edited.faces },
  ] as const;
  return (
    <article
      aria-label={objectName(t, object.name)}
      data-tutorial-id="edit.properties"
      className="flex flex-col gap-3"
    >
      <h3 className="font-medium">{objectName(t, object.name)}</h3>
      <p data-tutorial-id="edit.selected">
        {selected > 0
          ? t(`editing.selected.${kind}`, { count: selected })
          : t(`editing.none.${kind}`)}
      </p>
      {object.text && (
        <p data-tutorial-id="edit.text" className="text-small text-soft">
          {t('object.text.whileEditing')}
        </p>
      )}
      <SharedShape {...{ session, context }} selected={[object]} />
      {room && kind !== 'points' && (
        <dl className="facts">
          <div>
            <dt>{t('editing.size')}</dt>
            {/* Width, depth and height, as everywhere. */}
            <dd>{room.map((side) => formatLength(side, language, unit)).join(' × ')}</dd>
          </div>
        </dl>
      )}
      {openEdges > 0 && (
        <div data-tutorial-id="edit.openEdges" className="open-edges">
          <strong className="font-semibold">{t('editing.openEdges', { count: openEdges })}</strong>{' '}
          <span className="text-soft">{t('editing.openEdgesHelp')}</span>
          {level === 'advanced' && holeFinder && (
            <ToolButton
              {...{ tool: holeFinder, context }}
              side="left"
              iconSize={18}
              className="button mt-2 flex items-center gap-2"
            />
          )}
        </div>
      )}
      {sharpEdges > 0 && (
        <p data-tutorial-id="edit.sharpEdges" className="sharp-edges">
          <strong className="font-semibold">
            {t('editing.sharpEdges', { count: sharpEdges })}
          </strong>{' '}
          <span className="text-soft">{t('editing.sharpEdgesHelp')}</span>
        </p>
      )}
      {seamEdges > 0 && (
        <p data-tutorial-id="edit.seamEdges" className="seam-edges">
          <strong className="font-semibold">{t('editing.seamEdges', { count: seamEdges })}</strong>{' '}
          <span className="text-soft">{t('editing.seamEdgesHelp')}</span>
        </p>
      )}
      <ToolGroup title={t('editing.selecting')} group="selecting" context={context} />
      <PaintSection {...{ session, context }} materials={edited.materials} />
      <ToolGroup title={t('object.surface')} group="surface" context={context} />
      <ToolGroup title={t('editing.cleanup')} group="cleanup" context={context} />
      {level === 'advanced' && (
        <ToolGroup title={t('editing.form')} group="form" context={context} />
      )}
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
  );
}
