import { useTranslation } from 'react-i18next';
import type { CoreSession, ObjectId, ObjectInfo } from '../../session';
import { attempt } from '../tools/runTool';
import { objectName } from './objectName';
import { useSceneObjects } from './useSessionValue';

const MIXED = 'mixed';

/** Which object the selected ones follow. */
export function AttachField({
  session,
  selected,
}: {
  session: CoreSession;
  selected: readonly ObjectInfo[];
}) {
  const { t } = useTranslation();
  const objects = useSceneObjects(session);
  const leaders = new Set(selected.map(({ follows }) => follows));
  const [leader] = leaders;
  const value = leaders.size > 1 ? MIXED : String(leader ?? '');
  const ids = selected.map(({ id }) => id);

  function change(next: string) {
    attempt(() => {
      if (next === '') session.execute({ name: 'object.detach', params: { objects: ids } });
      else session.execute({ name: 'object.attach', params: { objects: ids, to: Number(next) } });
    });
  }
  return (
    <label className="flex flex-col gap-1">
      <span className="text-small font-semibold text-soft">{t('object.follows')}</span>
      <select
        data-tutorial-id="object.follows"
        value={value}
        onChange={(event) => {
          change(event.currentTarget.value);
          // Otherwise the next letter would search the list instead of choosing a tool.
          event.currentTarget.blur();
        }}
        className="field"
      >
        <option value="">{t('object.followsNothing')}</option>
        {value === MIXED && (
          <option value={MIXED} disabled>
            {t('object.followsMixed')}
          </option>
        )}
        {possibleLeaders(objects, new Set(ids)).map(({ id, name }) => (
          <option key={id} value={id}>
            {objectName(t, name)}
          </option>
        ))}
      </select>
    </label>
  );
}

/** Nothing can follow itself, not even through others; the core would refuse it. */
function possibleLeaders(objects: readonly ObjectInfo[], followers: ReadonlySet<ObjectId>) {
  const leaderOf = new Map(objects.map(({ id, follows }) => [id, follows]));
  return objects.filter((object) => {
    let id: ObjectId | null = object.id;
    while (id !== null && !followers.has(id)) id = leaderOf.get(id) ?? null;
    return id === null;
  });
}
