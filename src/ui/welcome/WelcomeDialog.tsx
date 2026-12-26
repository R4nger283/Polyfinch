import { CircleCheck, FilePlus, FolderOpen, GraduationCap } from 'lucide-react';
import { useEffect, useState, type ComponentType } from 'react';
import { useTranslation } from 'react-i18next';
import { platform, type RecentFile } from '../../platform';
import { Dialog } from '../components/Dialog';
import { formatMoment } from '../i18n/moments';
import { PlateIcon } from '../icons';
import { documentName, type Project } from '../project/project';
import { useUi } from '../state/store';
import { Examples } from './Examples';
import {
  lessonStart,
  lessonToOffer,
  recentToOffer,
  type LessonCard,
  type LessonOffer,
  type LessonProgress,
} from './startScreen';

interface WelcomeDialogProps {
  /** In the order in which they should be taken. */
  lessons: readonly LessonCard[];
  progress: LessonProgress;
  project: Pick<Project, 'begin' | 'beginWith' | 'open' | 'openFile'>;
  showAtStart: boolean;
  onShowAtStart(show: boolean): void;
  /** The window has closed already: the open model may have to be asked about first. */
  onLesson(id: string, from: 'beginning' | 'whereLeft'): void;
  /** The same as `project.begin`, but for something that will be printed. */
  onPrint(): Promise<void>;
  /** The questions of the first start, once more. */
  onQuestions(): void;
  onClose(): void;
}

/** Where to begin: a lesson, a new model or one from last time. Closing it leaves the new model. */
export function WelcomeDialog(props: WelcomeDialogProps) {
  const { t } = useTranslation();
  const { lessons, progress, project } = props;
  const recent = useRecentFiles();

  function leaveFor(action: () => Promise<void>) {
    // There is only room for one window, and the action may have a question.
    props.onClose();
    void action();
  }
  function startLesson(id: string) {
    props.onClose();
    props.onLesson(id, lessonStart(id, progress));
  }

  return (
    <Dialog
      tutorialId="dialog.welcome"
      title={t('welcome.title')}
      description={t('welcome.description')}
      onClose={() => {
        props.onClose();
      }}
      wide
      actions={
        <>
          <ShowAtStart
            show={props.showAtStart}
            onChange={(show) => {
              props.onShowAtStart(show);
            }}
          />
          <button
            type="button"
            data-tutorial-id="welcome.questions"
            onClick={() => {
              props.onQuestions();
            }}
            className="min-h-9 rounded-lg px-3 text-small text-soft hover:bg-raised hover:text-ink"
          >
            {t('welcome.questions')}
          </button>
        </>
      }
    >
      <div className="grid items-start gap-x-6 gap-y-5 sm:grid-cols-[3fr_2fr]">
        {lessons.length > 0 && <Lessons {...{ lessons, progress }} onStart={startLesson} />}
        <div className="flex min-w-0 flex-col gap-5">
          <section>
            <Heading>{t('welcome.own')}</Heading>
            <div className="flex flex-col gap-2">
              <Way
                name="new"
                icon={FilePlus}
                onChoose={() => {
                  leaveFor(() => project.begin());
                }}
              />
              <Way
                name="print"
                icon={PlateIcon}
                onChoose={() => {
                  leaveFor(() => props.onPrint());
                }}
              />
              <Way
                name="open"
                icon={FolderOpen}
                onChoose={() => {
                  leaveFor(() => project.open());
                }}
              />
            </div>
          </section>
          {recent.length > 0 && (
            <section>
              <Heading>{t('project.recent.name')}</Heading>
              <RecentFiles
                files={recent}
                onOpen={({ file }) => {
                  leaveFor(() => project.openFile(file));
                }}
              />
            </section>
          )}
        </div>
      </div>
      <section className="mt-5">
        <Heading>{t('welcome.examples.title')}</Heading>
        <Examples
          onOpen={(open) => {
            leaveFor(() => open(project));
          }}
        />
      </section>
    </Dialog>
  );
}

function Heading({ children }: { children: string }) {
  return <h3 className="mb-1.5 font-semibold">{children}</h3>;
}

interface LessonsProps {
  lessons: readonly LessonCard[];
  progress: LessonProgress;
  onStart(id: string): void;
}

function Lessons(props: LessonsProps) {
  const { t } = useTranslation();
  const { lessons, progress } = props;
  const language = useUi((state) => state.settings.language);
  const offer = lessonToOffer(lessons, progress);
  return (
    <section>
      <Heading>{t('tool.lessons.name')}</Heading>
      {offer && (
        <OfferedLesson
          offer={offer}
          onStart={() => {
            props.onStart(offer.lesson.id);
          }}
        />
      )}
      <ul className="mt-2 flex flex-col">
        {lessons
          .filter((lesson) => lesson !== offer?.lesson)
          .map(({ id, title, minutes }) => (
            <li key={id}>
              <button
                type="button"
                data-tutorial-id={`welcome.lesson.${id}`}
                onClick={() => {
                  props.onStart(id);
                }}
                className="list-row min-h-9 gap-2.5"
              >
                {progress.completed.includes(id) ? (
                  <CircleCheck
                    size={18}
                    role="img"
                    aria-label={t('tutorial.done')}
                    className="shrink-0 text-accent"
                  />
                ) : (
                  <GraduationCap size={18} aria-hidden className="shrink-0 text-soft" />
                )}
                <span className="min-w-0 grow truncate">{title[language]}</span>
                <span className="shrink-0 text-small text-soft">
                  {t('tutorial.minutes', { count: minutes })}
                </span>
              </button>
            </li>
          ))}
      </ul>
    </section>
  );
}

interface OfferedLessonProps {
  offer: LessonOffer<LessonCard>;
  onStart(): void;
}

function OfferedLesson(props: OfferedLessonProps) {
  const { t } = useTranslation();
  const { lesson, reason } = props.offer;
  const language = useUi((state) => state.settings.language);
  return (
    <article className="rounded-lg border border-accent bg-raised px-4 py-3">
      <p className="text-small font-medium text-accent">{t(`welcome.offer.${reason}`)}</p>
      <h4 className="mt-0.5 text-mode font-semibold">{lesson.title[language]}</h4>
      <p className="mt-0.5 text-soft">{lesson.summary[language]}</p>
      <div className="mt-3 flex items-center gap-3">
        <button
          type="button"
          data-tutorial-id={`welcome.lesson.${lesson.id}`}
          onClick={() => {
            props.onStart();
          }}
          className="button button-main"
        >
          {t(reason === 'resume' ? 'welcome.goOn' : 'tutorial.start')}
        </button>
        <span className="text-small text-soft">
          {t('tutorial.minutes', { count: lesson.minutes })}
        </span>
      </div>
    </article>
  );
}

interface WayProps {
  name: 'new' | 'print' | 'open';
  icon: ComponentType<{ size: number; className: string }>;
  onChoose(): void;
}

/** A large button that says what will happen. */
function Way(props: WayProps) {
  const { t } = useTranslation();
  const { name, icon: Icon } = props;
  return (
    <button
      type="button"
      data-tutorial-id={`welcome.${name}`}
      onClick={() => {
        props.onChoose();
      }}
      className="flex items-center gap-3 rounded-lg border border-line px-3 py-2 text-left hover:border-dash hover:bg-raised"
    >
      <Icon size={22} aria-hidden className="shrink-0 text-soft" />
      <span className="flex min-w-0 flex-col">
        <span className="font-medium">{t(`welcome.${name}.name`)}</span>
        <span className="text-small text-soft">{t(`welcome.${name}.note`)}</span>
      </span>
    </button>
  );
}

interface RecentFilesProps {
  files: readonly RecentFile[];
  onOpen(file: RecentFile): void;
}

function RecentFiles(props: RecentFilesProps) {
  const language = useUi((state) => state.settings.language);
  return (
    <ul className="flex flex-col">
      {props.files.map((recent) => (
        <li key={recent.file.id}>
          <button
            type="button"
            data-tutorial-id="welcome.recentFile"
            // Two files may have the same name; a browser does not tell the place.
            title={recent.file.path || undefined}
            onClick={() => {
              props.onOpen(recent);
            }}
            className="list-row min-h-9 gap-3"
          >
            <span className="min-w-0 grow truncate">{documentName(recent.file.name)}</span>
            <span className="shrink-0 text-small text-soft">
              {formatMoment(recent.openedAt, language)}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

interface ShowAtStartProps {
  show: boolean;
  onChange(show: boolean): void;
}

function ShowAtStart(props: ShowAtStartProps) {
  const { t } = useTranslation();
  return (
    <label className="mr-auto flex min-h-9 cursor-pointer items-center gap-2 text-small text-soft">
      <input
        type="checkbox"
        checked={!props.show}
        data-tutorial-id="welcome.notAtStart"
        onChange={({ target }) => {
          props.onChange(!target.checked);
        }}
        className="size-4 cursor-pointer accent-accent"
      />
      {t('welcome.notAtStart')}
      {!props.show && <span>{t('welcome.later')}</span>}
    </label>
  );
}

/** Empty until the list has been read, and when that fails: the rest of the window works. */
function useRecentFiles(): RecentFile[] {
  const [files, setFiles] = useState<RecentFile[]>([]);
  useEffect(() => {
    let isOpen = true;
    platform.recentFiles.list().then(
      (list) => {
        if (isOpen) setFiles(recentToOffer(list));
      },
      (error: unknown) => {
        platform.log('warn', `Recent files could not be read: ${String(error)}`);
      },
    );
    return () => {
      isOpen = false;
    };
  }, []);
  return files;
}
