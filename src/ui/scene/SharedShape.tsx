import { useTranslation } from 'react-i18next';
import type { CoreSession, ObjectInfo } from '../../session';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import { ToolGroup } from '../tools/ToolGroup';
import { useEditing } from '../tools/useEditing';
import { sharingOf } from './sharing';
import { useSceneObjects } from './useSessionValue';

interface SharedShapeProps {
  session: CoreSession;
  context: ToolContext | null;
  selected: readonly ObjectInfo[];
}

/**
 * Copies that change together: making one, ending that, and a note where it is so. Everybody sees
 * the note, because an opened file can have such copies; without any there is only something to
 * offer in Advanced mode.
 */
export function SharedShape({ session, context, selected }: SharedShapeProps) {
  const { t } = useTranslation();
  const sharing = sharingOf(selected, useSceneObjects(session));
  const level = useUi((state) => state.settings.level);
  const isEditing = useEditing(session) !== null;
  if (!sharing && (level === 'basic' || isEditing)) return null;
  return (
    <div className="flex flex-col gap-1">
      <ToolGroup title={t('object.sharedShape')} group="sharing" context={context} />
      {sharing && (
        <p data-tutorial-id="object.sharedWith" className="text-small text-soft">
          {sharing.others > 0
            ? t('object.sharedWith', { count: sharing.others })
            : t('object.sharedSelected', { count: sharing.selected })}
        </p>
      )}
    </div>
  );
}
