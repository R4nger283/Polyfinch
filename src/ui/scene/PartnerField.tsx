import { useTranslation } from 'react-i18next';
import type { CoreSession, Modifier, ObjectId } from '../../session';
import { Select } from '../components/Select';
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
  const partner = others.find(({ id }) => id === modifier.with);
  return (
    <div className="flex items-center justify-between gap-3">
      <span aria-hidden className="text-soft">
        {t('field.partner')}
      </span>
      <Select
        tutorialId={tutorialId}
        label={t('field.partner')}
        value={partner ? String(partner.id) : ''}
        text={partner ? objectName(t, partner.name) : t('field.noPartner')}
        choices={() => [
          { value: '', text: t('field.noPartner') },
          ...others.map(({ id, name }) => ({ value: String(id), text: objectName(t, name) })),
        ]}
        onChange={(value) => {
          const { kind, how } = modifier;
          const rest = { kind, ...(how && { how }) };
          onChange(value === '' ? rest : { ...rest, with: Number(value) });
        }}
        className="w-36 shrink-0"
      />
    </div>
  );
}
