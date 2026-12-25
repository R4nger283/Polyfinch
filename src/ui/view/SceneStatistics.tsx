import { useTranslation } from 'react-i18next';
import type { CoreSession } from '../../session';
import { formatCount } from '../i18n/numbers';
import { useSessionValue } from '../scene/useSessionValue';
import { useUi } from '../state/store';

const readCounts = (session: CoreSession) => session.counts();
const rows = ['objects', 'points', 'edges', 'faces', 'triangles'] as const;

/** How much there is, in the corner above the size of the grid. */
export function SceneStatistics({ session }: { session: CoreSession }) {
  const { t } = useTranslation();
  const language = useUi((state) => state.settings.language);
  const { selected, scene } = useSessionValue(session, readCounts);
  return (
    <table data-tutorial-id="viewport.statistics" className="statistics">
      <caption className="sr-only">{t('viewSettings.statistics.name')}</caption>
      <thead>
        <tr>
          <td />
          <th scope="col">{t('viewSettings.statistics.selected')}</th>
          <th scope="col">{t('viewSettings.statistics.scene')}</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((row) => (
          <tr key={row} data-tutorial-id={`statistics.${row}`}>
            <th scope="row">{t(`viewSettings.statistics.${row}`)}</th>
            <td>{formatCount(selected[row], language)}</td>
            <td>{formatCount(scene[row], language)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
