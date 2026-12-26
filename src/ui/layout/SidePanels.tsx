import { History, ListTree, Ruler, SlidersHorizontal } from 'lucide-react';
import { useEffect, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import type { CoreSession } from '../../session';
import { Panel } from '../components/Panel';
import { PrintPanel } from '../printing/PrintPanel';
import { EditProperties } from '../scene/EditProperties';
import { HistoryList } from '../scene/HistoryList';
import { LastOperation } from '../scene/LastOperation';
import { ObjectProperties, SelectionSummary } from '../scene/ObjectProperties';
import { SceneList } from '../scene/SceneList';
import { sceneTree, selectedGroup } from '../scene/tree';
import {
  useListedObjects,
  useSceneGroups,
  useSceneObjects,
  useSessionValue,
} from '../scene/useSessionValue';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';

interface SidePanelsProps {
  session: CoreSession;
  context: ToolContext | null;
}

const readEdited = (session: CoreSession) => session.editInfo();

export function SidePanels({ session, context }: SidePanelsProps) {
  const { t } = useTranslation();
  const objects = useSceneObjects(session);
  const selected = objects.filter((object) => object.selected);
  const [only] = selected;
  const edited = useSessionValue(session, readEdited);
  const editedObject = objects.find(({ id }) => id === edited?.object);
  const groups = useSceneGroups(session);
  const listed = useListedObjects(session);
  const tree = useMemo(() => sceneTree(listed, groups), [listed, groups]);
  const level = useUi((state) => state.settings.level);
  const editedId = edited?.object;
  useEffect(() => {
    // The menus of its tools end with what is edited, whatever ended that, e.g. another file.
    // Otherwise one that was open would open by itself the next time.
    useUi.getState().openToolMenu(null);
  }, [editedId]);
  const historyIsOpen = useUi((state) => !state.closedPanels.includes('history'));
  const isCheckingPrint = useUi((state) => state.isCheckingPrint);
  return (
    <aside aria-label={t('panel.label')} className="flex w-72 shrink-0 flex-col gap-2">
      <div className="flex min-h-0 grow flex-col gap-2 overflow-y-auto">
        {isCheckingPrint && context && <PrintPanel context={context} />}
        <Panel
          id="scene"
          nameKey="panel.scene.name"
          blenderKey="panel.scene.blender"
          icon={<ListTree size={18} aria-hidden />}
        >
          {objects.length === 0 ? (
            <p className="text-soft">{t('panel.scene.empty')}</p>
          ) : (
            <SceneList {...{ session, context, tree }} objects={listed} />
          )}
        </Panel>
        <Panel
          id="properties"
          nameKey="panel.properties.name"
          blenderKey="panel.properties.blender"
          icon={<Ruler size={18} aria-hidden />}
        >
          {!only && <p className="text-soft">{t('panel.properties.empty')}</p>}
          {edited && editedObject && (
            <EditProperties {...{ session, edited, context }} object={editedObject} />
          )}
          {only && !edited && selected.length === 1 && (
            <ObjectProperties {...{ session, context }} object={only} />
          )}
          {selected.length > 1 && (
            <SelectionSummary
              {...{ session, context }}
              objects={selected}
              group={selectedGroup(tree, selected.length)}
            />
          )}
        </Panel>
        {level === 'advanced' && (
          <Panel
            id="history"
            nameKey="panel.history.name"
            blenderKey="panel.history.blender"
            icon={<History size={18} aria-hidden />}
          >
            {/* Hundreds of rows that nobody sees would be drawn again after every step. */}
            {historyIsOpen && <HistoryList session={session} />}
          </Panel>
        )}
      </div>
      {/* Always in sight: this is where a drag is put right afterwards. */}
      <div className="max-h-1/2 shrink-0 overflow-y-auto">
        <Panel
          id="lastOperation"
          nameKey="panel.lastOperation.name"
          blenderKey="panel.lastOperation.blender"
          icon={<SlidersHorizontal size={18} aria-hidden />}
        >
          <LastOperation session={session} />
        </Panel>
      </div>
    </aside>
  );
}
