import { useTranslation } from 'react-i18next';
import type { CoreSession, Modifier, ObjectId } from '../../session';
import { objectName } from './objectName';
import { useSceneObjects } from './useSessionValue';

interface PartnerFieldProps {
  session: CoreSession;
  /** The one that has the effect. */
  object: ObjectId;
  modifier: Extract<Modifier, { kind: 'combine' }>;
  tutorialId: string;
  onChange: (modifier: Modifier) => void;
}

/** With which other object an effect works. */
export function PartnerField(props: PartnerFieldProps) {
  const { session, object, modifier, tutorialId, onChange } = props;
  const { t } = useTranslation();
  const others = useSceneObjects(session).filter(({ id, image }) => id !== object && !image);
  return (
    <label className="flex items-center justify-between gap-3">
      <span className="text-soft">{t('field.partner')}</span>
      <select
        data-tutorial-id={tutorialId}
        value={modifier.with ?? ''}
        onChange={(event) => {
          const { value } = event.currentTarget;
          const { kind, how } = modifier;
          const rest = { kind, ...(how && { how }) };
          onChange(value === '' ? rest : { ...rest, with: Number(value) });
          // Otherwise the next letter would search the list instead of choosing a tool.
          event.currentTarget.blur();
        }}
        className="field w-36 shrink-0"
      >
        <option value="">{t('field.noPartner')}</option>
        {others.map(({ id, name }) => (
          <option key={id} value={id}>
            {objectName(t, name)}
          </option>
        ))}
      </select>
    </label>
  );
}
