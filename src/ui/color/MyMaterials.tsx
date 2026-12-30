import { Palette, Pencil, Trash2, TriangleAlert } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { CoreSession, ObjectId } from '../../session';
import { TextField } from '../components/ValueField';
import { showProblem } from '../errors/showProblem';
import { inOrder, type Kept } from '../kept/keptFiles';
import type { ToolContext } from '../tools/registry';
import { ToolGroup } from '../tools/ToolGroup';
import { paintSaved, readMaterial, savedMaterials } from './savedMaterials';
import { showMaterials } from './showMaterials';
import { PaintButton, PaintHeading } from './Swatch';

interface MyMaterialsProps {
  session: CoreSession;
  context: ToolContext | null;
  /** What a click paints; without it the selected faces of the edited object. */
  objects?: readonly ObjectId[];
  /** The name that somebody gave to the material of the selected things. */
  shown: string | null;
}

/** The materials that the user keeps for all projects: a click paints with them. */
export function MyMaterials({ session, context, objects, shown }: MyMaterialsProps) {
  const { t, i18n } = useTranslation();
  const all = savedMaterials.useKept((state) => state.all);
  useEffect(() => {
    const controller = new AbortController();
    savedMaterials.read(session, controller.signal).catch(showProblem);
    return () => {
      controller.abort();
    };
  }, [session]);
  const sorted = useMemo(() => inOrder(all ?? [], i18n.language), [all, i18n.language]);
  return (
    <section aria-label={t('myMaterials.title')} className="flex flex-col gap-2">
      <PaintHeading title={t('myMaterials.title')} named={null} />
      {sorted.length > 0 ? (
        // The room above and below is for the frame of a name that is being typed.
        <ul className="-my-1 flex max-h-45 flex-col overflow-y-auto py-1">
          {sorted.map((material) => (
            <li key={material.file.id}>
              <Row
                {...{ session, context, material }}
                isOn={shown === material.name}
                onPress={() => {
                  showMaterials();
                  const on = objects ? { objects: [...objects] } : { faces: null };
                  void paintSaved(session, material, on);
                }}
              />
            </li>
          ))}
        </ul>
      ) : (
        all && <p className="text-small text-soft">{t('myMaterials.empty')}</p>
      )}
      <ToolGroup title={null} group="material" context={context} />
    </section>
  );
}

interface RowProps {
  session: CoreSession;
  context: ToolContext | null;
  material: Kept;
  isOn: boolean;
  onPress: () => void;
}

function Row({ session, context, material, isOn, onPress }: RowProps) {
  const { t } = useTranslation();
  const isNaming = savedMaterials.useKept((state) => state.naming === material.file.id);
  const [isAsking, setAsking] = useState(false);
  const { name, isUnreadable } = material;
  if (isAsking)
    return (
      <Question
        {...{ material }}
        onNo={() => {
          setAsking(false);
        }}
      />
    );
  if (isNaming)
    return (
      <div className="flex h-8 items-center gap-2 px-1">
        <Picture {...{ material }} />
        <TextField
          autoFocus
          label={t('myMaterials.name')}
          shown={name}
          onEnter={(text) => {
            void savedMaterials.rename(material, text);
          }}
          onDone={() => {
            savedMaterials.useKept.setState({ naming: null });
          }}
          tutorialId="myMaterials.name"
          className="min-w-0 grow px-1.5"
        />
      </div>
    );
  return (
    <div className="flex">
      <PaintButton
        {...{ name, context, isOn, onPress }}
        isMaterial
        paint={() => readMaterial(session, material)}
        tutorialId="myMaterials.paint"
        className="material-row"
      >
        <Picture {...{ material }} />
        <span className="truncate" title={name}>
          {name}
        </span>
        {isUnreadable && <span className="shrink-0 text-soft">{t('myMaterials.unreadable')}</span>}
      </PaintButton>
      <button
        type="button"
        aria-label={t('myMaterials.rename', { name })}
        data-tutorial-id="myMaterials.rename"
        onClick={() => {
          savedMaterials.useKept.setState({ naming: material.file.id });
        }}
        className="icon-button"
      >
        <Pencil size={16} aria-hidden />
      </button>
      <button
        type="button"
        aria-label={t('myMaterials.remove', { name })}
        data-tutorial-id="myMaterials.remove"
        onClick={() => {
          setAsking(true);
        }}
        className="icon-button"
      >
        <Trash2 size={16} aria-hidden />
      </button>
    </div>
  );
}

function Picture({ material: { picture, isUnreadable } }: { material: Kept }) {
  if (picture)
    return <img src={picture} alt="" draggable={false} className="size-7 shrink-0 rounded-full" />;
  const Icon = isUnreadable ? TriangleAlert : Palette;
  return (
    <span className="grid size-7 shrink-0 place-items-center text-soft">
      {/* While its file is being read there is nothing to say yet. */}
      {picture === null && <Icon size={18} aria-hidden />}
    </span>
  );
}

/** In place of the material: deleting it cannot be undone. */
function Question({ material, onNo }: { material: Kept; onNo: () => void }) {
  const { t } = useTranslation();
  const label = t('myMaterials.remove', { name: material.name });
  return (
    <div role="group" aria-label={label} className="flex h-8 items-center gap-1 px-1">
      <Picture {...{ material }} />
      <span className="ml-1 min-w-0 grow truncate font-semibold">{t('myMaterials.question')}</span>
      <button
        type="button"
        data-tutorial-id="myMaterials.remove.yes"
        onClick={() => {
          void savedMaterials.remove(material);
        }}
        className="button min-h-8 px-2 text-small"
      >
        {t('myMaterials.yes')}
      </button>
      <button
        autoFocus
        type="button"
        data-tutorial-id="myMaterials.remove.no"
        onClick={onNo}
        className="button min-h-8 px-2 text-small"
      >
        {t('myMaterials.no')}
      </button>
    </div>
  );
}
