import { useTranslation } from 'react-i18next';
import type { Project } from '../project/project';
import { useUi } from '../state/store';
import { examplePicture, examples, loadExample, type ExampleId } from './exampleModels';

type ProjectWithScenes = Pick<Project, 'beginWith'>;

interface ExamplesProps {
  onOpen(open: (project: ProjectWithScenes) => Promise<void>): void;
}

/** Models to take apart. What opens is a copy, so nothing can happen to them. */
export function Examples(props: ExamplesProps) {
  const { t } = useTranslation();
  const { language, theme } = useUi((state) => state.settings);

  const open = (id: ExampleId) => async (project: ProjectWithScenes) => {
    const name = t(`welcome.examples.${id}`);
    // Opening leaves the view where it was, which may show the feet of a rocket only.
    if (await project.beginWith(() => loadExample(id, language), name)) {
      useUi.getState().viewport?.showAll();
    }
  };

  return (
    <ul className="grid grid-cols-2 gap-2 sm:grid-cols-4">
      {examples.map((id) => (
        <li key={id}>
          <button
            type="button"
            data-tutorial-id={`welcome.example.${id}`}
            onClick={() => {
              props.onOpen(open(id));
            }}
            className="flex h-full w-full flex-col overflow-hidden rounded-lg border border-line text-left hover:border-dash hover:bg-raised"
          >
            <img
              src={examplePicture(id, theme)}
              alt=""
              className="aspect-[4/3] w-full object-cover"
            />
            <span className="px-2.5 py-1.5 text-small font-medium">
              {t(`welcome.examples.${id}`)}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}
