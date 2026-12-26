import { TriangleAlert } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { ObjectInfo } from '../../session';

/** What a hole or the partner of an effect is there for, and why a hole does not cut an object. */
export function ObjectRole({ object: { hole, role, uncut } }: { object: ObjectInfo }) {
  const { t } = useTranslation();
  const kind = hole ? (role === 'tool' ? 'cuts' : 'alone') : role === 'tool' ? 'partner' : null;
  return (
    <>
      {kind && (
        <p data-tutorial-id="object.role" className="text-small text-soft">
          {t(`object.role.${kind}`)}
        </p>
      )}
      {uncut && (
        <p data-tutorial-id="object.uncut" className="flex gap-2 text-small">
          {/* Nothing is wrong if the hole is there for another object in the group. */}
          {uncut !== 'notTouching' && (
            <TriangleAlert size={16} aria-hidden className="mt-0.5 shrink-0 text-accent" />
          )}
          {t(`object.uncut.${uncut}`)}
        </p>
      )}
    </>
  );
}
