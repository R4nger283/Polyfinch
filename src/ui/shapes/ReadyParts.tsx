import { useTranslation } from 'react-i18next';
import type { ToolContext } from '../tools/registry';
import { addPart, partPicture, readyParts, type PartSection } from './library';

/** Things that come with the program: a click adds one. */
export function ReadyParts({ context, section }: { context: ToolContext; section: PartSection }) {
  const { t } = useTranslation();
  return (
    <section aria-label={t(`shapeSections.${section}`)}>
      <p className="mt-2 text-small text-soft">{t('readyParts.hint')}</p>
      <ul className="mt-2 grid grid-cols-3 gap-2">
        {readyParts[section].map((id) => (
          <li key={id}>
            <button
              type="button"
              data-tutorial-id={`readyParts.${id}`}
              onClick={() => {
                void addPart(context, id);
              }}
              className="shape-tile"
            >
              <span className="shape-picture">
                <img src={partPicture(id)} alt="" draggable={false} className="size-full" />
              </span>
              <span className="shape-name">{t(`readyParts.${id}`)}</span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
