import { Pencil, Plus, Shapes, Trash2, TriangleAlert } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { CoreSession } from '../../session';
import { TextField } from '../components/ValueField';
import { showProblem } from '../errors/showProblem';
import { useSessionValue } from '../scene/useSessionValue';
import { tools, type ToolContext } from '../tools/registry';
import { runTool } from '../tools/runTool';
import { selectedIds } from '../tools/selected';
import {
  addShape,
  inOrder,
  readShapes,
  removeShape,
  renameShape,
  useSavedShapes,
  type SavedShape,
} from './savedShapes';

const readHasSelection = (session: CoreSession) => selectedIds(session).length > 0;

/** What the user keeps for all projects: a click adds it. */
export function MyShapes({ context }: { context: ToolContext }) {
  const { session } = context;
  const { t, i18n } = useTranslation();
  const shapes = useSavedShapes((state) => state.shapes);
  useEffect(() => {
    const controller = new AbortController();
    readShapes(session, controller.signal).catch(showProblem);
    return () => {
      controller.abort();
    };
  }, [session]);
  const sorted = useMemo(() => inOrder(shapes ?? [], i18n.language), [shapes, i18n.language]);
  return (
    <section aria-labelledby="my-shapes" className="mt-3">
      <h3 id="my-shapes" className="font-semibold">
        {t('myShapes.title')}
      </h3>
      <p className="mt-0.5 text-small text-soft">
        {t(shapes?.length === 0 ? 'myShapes.empty' : 'myShapes.hint')}
      </p>
      <ul className="mt-2 grid grid-cols-3 gap-2">
        <li>
          <KeepTile context={context} />
        </li>
        {sorted.map((shape) => (
          <li key={shape.file.id}>
            <ShapeTile {...{ context, shape }} />
          </li>
        ))}
      </ul>
    </section>
  );
}

function KeepTile({ context }: { context: ToolContext }) {
  const { t } = useTranslation();
  const hasSelection = useSessionValue(context.session, readHasSelection);
  return (
    <button
      type="button"
      // It still answers, and says what is missing.
      aria-disabled={!hasSelection}
      data-tutorial-id="myShapes.keep"
      onClick={() => {
        const tool = tools.find(({ id }) => id === 'keepShape');
        if (tool) runTool(tool, context);
      }}
      className="shape-tile"
    >
      <span className="shape-picture border border-dashed border-dash bg-transparent">
        <Plus size={28} aria-hidden />
      </span>
      <span className="shape-name">{t('myShapes.keep')}</span>
    </button>
  );
}

function ShapeTile({ context, shape }: { context: ToolContext; shape: SavedShape }) {
  const { t } = useTranslation();
  const isNaming = useSavedShapes((state) => state.naming === shape.file.id);
  const [isAsking, setAsking] = useState(false);
  const { name, isUnreadable } = shape;
  if (isAsking)
    return (
      <Question
        {...{ shape }}
        onNo={() => {
          setAsking(false);
        }}
      />
    );
  return (
    <div className="group relative">
      <button
        type="button"
        // A long one is cut off below the picture, and while it is being typed there is none.
        title={name}
        data-tutorial-id="myShapes.add"
        onClick={() => {
          void addShape(context, shape);
        }}
        className="shape-tile"
      >
        <Picture shape={shape} />
        {!isNaming && (
          <span className="shape-name">
            {name}
            {isUnreadable && <span className="block text-soft">{t('myShapes.unreadable')}</span>}
          </span>
        )}
      </button>
      {isNaming ? (
        <TextField
          autoFocus
          label={t('myShapes.name')}
          shown={name}
          onEnter={(text) => {
            void renameShape(shape, text);
          }}
          onDone={() => {
            useSavedShapes.setState({ naming: null });
          }}
          tutorialId="myShapes.name"
          className="mt-1 w-full px-1.5 text-small"
        />
      ) : (
        <div className="shape-actions">
          <button
            type="button"
            aria-label={t('myShapes.rename', { name })}
            data-tutorial-id="myShapes.rename"
            onClick={() => {
              useSavedShapes.setState({ naming: shape.file.id });
            }}
          >
            <Pencil size={16} aria-hidden />
          </button>
          <button
            type="button"
            aria-label={t('myShapes.remove', { name })}
            data-tutorial-id="myShapes.remove"
            onClick={() => {
              setAsking(true);
            }}
          >
            <Trash2 size={16} aria-hidden />
          </button>
        </div>
      )}
    </div>
  );
}

function Picture({ shape: { picture, isUnreadable } }: { shape: SavedShape }) {
  const Icon = isUnreadable ? TriangleAlert : Shapes;
  return (
    <span className="shape-picture">
      {picture ? (
        <img src={picture} alt="" draggable={false} className="size-full" />
      ) : (
        // While its file is being read there is nothing to say yet.
        picture === null && <Icon size={28} aria-hidden className="text-soft" />
      )}
    </span>
  );
}

/** In place of the shape: deleting it cannot be undone. */
function Question({ shape, onNo }: { shape: SavedShape; onNo: () => void }) {
  const { t } = useTranslation();
  return (
    <div role="group" aria-label={t('myShapes.remove', { name: shape.name })}>
      <div className="shape-picture flex-col gap-1.5 p-1.5">
        <p className="text-small font-semibold">{t('myShapes.question')}</p>
        <button
          type="button"
          data-tutorial-id="myShapes.remove.yes"
          onClick={() => {
            void removeShape(shape);
          }}
          className="button min-h-8 w-full px-2 text-small"
        >
          {t('myShapes.yes')}
        </button>
        <button
          autoFocus
          type="button"
          data-tutorial-id="myShapes.remove.no"
          onClick={onNo}
          className="button min-h-8 w-full px-2 text-small"
        >
          {t('myShapes.no')}
        </button>
      </div>
      <span className="shape-name">{shape.name}</span>
    </div>
  );
}
