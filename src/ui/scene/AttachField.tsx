import { useTranslation } from 'react-i18next';
import type { CoreSession, ObjectId, ObjectInfo } from '../../session';
import { Select } from '../components/Select';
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
  const followed = objects.find(({ id }) => id === leader);
  const one = followed ? objectName(t, followed.name) : t('object.followsNothing');
  const text = value === MIXED ? t('object.followsMixed') : one;

  function change(next: string) {
    attempt(() => {
      if (next === '') session.execute({ name: 'object.detach', params: { objects: ids } });
      else session.execute({ name: 'object.attach', params: { objects: ids, to: Number(next) } });
    });
  }
  return (
    <div className="flex flex-col gap-1">
      <span aria-hidden className="text-small font-semibold text-soft">
        {t('object.follows')}
      </span>
      <Select
        tutorialId="object.follows"
        label={t('object.follows')}
        value={value}
        text={text}
        choices={() => [
          { value: '', text: t('object.followsNothing') },
          ...possibleLeaders(objects, new Set(ids)).map(({ id, name }) => ({
            value: String(id),
            text: objectName(t, name),
          })),
        ]}
        onChange={change}
      />
    </div>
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
