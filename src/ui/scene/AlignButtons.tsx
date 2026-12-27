import { useTranslation } from 'react-i18next';
import type { Command, CoreSession, ObjectId } from '../../session';
import { Hint } from '../components/Hint';
import * as icons from '../icons';
import { useUi } from '../state/store';
import { attempt } from '../tools/runTool';

type AlignTo = Extract<Command, { name: 'object.align' }>['params']['to'];

const rows = ['x', 'y', 'z'] as const;
const places: readonly AlignTo[] = ['min', 'center', 'max'];

/** Lines the selected objects up, or gives them equal gaps, separately for each direction. */
export function AlignButtons({
  session,
  objects,
}: {
  session: CoreSession;
  objects: readonly ObjectId[];
}) {
  const { t } = useTranslation();
  const run = (command: Command) => () => {
    attempt(() => {
      session.execute(command);
    });
  };
  const ids = [...objects];
  // Chosen in the 3D view, for the handles there; it counts for as long as it is one of them.
  const chosen = useUi((state) => state.alignAnchor);
  const anchor = chosen !== null && ids.includes(chosen) ? { anchor: chosen } : {};
  return (
    <section aria-label={t('align.title')} data-tutorial-id="align">
      <h4 aria-hidden className="text-small font-semibold text-soft">
        {t('align.title')}
      </h4>
      {rows.map((axis) => (
        <div key={axis} className="mt-1 flex items-center gap-1">
          <span aria-hidden className="grow text-soft">
            {t(`align.${axis}.name`)}
          </span>
          {places.map((to) => (
            <Hint key={to} title={t(`align.${axis}.${to}`)} side="bottom">
              <button
                type="button"
                aria-label={t(`align.${axis}.${to}`)}
                data-tutorial-id={`align.${axis}.${to}`}
                onClick={run({
                  name: 'object.align',
                  params: { objects: ids, axis, to, ...anchor },
                })}
                className="icon-button"
              >
                <icons.AlignIcon axis={axis} to={to} size={18} aria-hidden />
              </button>
            </Hint>
          ))}
          <Hint
            title={t('align.distribute')}
            description={t('align.distributeDescription')}
            side="bottom"
          >
            <button
              type="button"
              aria-label={`${t('align.distribute')}: ${t(`align.${axis}.name`)}`}
              data-tutorial-id={`align.${axis}.distribute`}
              onClick={run({ name: 'object.distribute', params: { objects: ids, axis } })}
              className="icon-button ml-2"
            >
              <icons.DistributeIcon axis={axis} size={18} aria-hidden />
            </button>
          </Hint>
        </div>
      ))}
    </section>
  );
}
