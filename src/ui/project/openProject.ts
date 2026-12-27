import i18next from 'i18next';
import { platform, type FileRef } from '../../platform';
import type { CoreSession } from '../../session';
import { showProblem } from '../errors/showProblem';
import { finishJobs, holdsUpWindow, withJob } from '../jobs/withJob';
import { useUi } from '../state/store';
import { offerStartScreen, startFacts } from '../welcome/startScreen';
import { DEFAULT_CAMERA, type Viewport } from '../../viewport';
import { createProject, type Project, type Replaced } from './project';

const AUTOSAVE_INTERVAL = 5 * 60 * 1000;

/** Connects the document of the session with the window: title, questions, messages, recovery. */
export function openProject(session: CoreSession): Project {
  const ui = useUi.getState();
  const project = createProject({
    session,
    platform,
    texts: () => ({
      untitled: i18next.t('project.untitled'),
      open: i18next.t('tool.openFile.name'),
      saveAs: i18next.t('tool.saveAs.name'),
      filters: [
        { label: i18next.t('project.fileKind'), extensions: ['polyfinch'] },
        { label: i18next.t('project.backupKind'), extensions: ['bak'] },
      ],
    }),
    picture: () => useUi.getState().viewport?.picture() ?? Promise.resolve(null),
    askUnsaved: () =>
      new Promise((resolve) => {
        useUi.setState({
          unsavedQuestion: (answer) => {
            useUi.setState({ unsavedQuestion: null });
            resolve(answer);
          },
        });
      }),
    working: withJob,
    onState: (state) => {
      const { project: known } = useUi.getState();
      const isKnown = (['name', 'file', 'modified'] as const).every((k) => known[k] === state[k]);
      if (isKnown) return;
      useUi.setState({ project: state });
      platform.setTitle({ name: state.name, unsaved: state.modified });
    },
    onReplaced: lookAtOther,
    onSaved: (name) => {
      ui.notify({ kind: 'saved', name });
    },
    onProblem: showProblem,
    onNotKept: () => {
      ui.notify({ kind: 'recoveryNotKept' });
    },
  });

  // Behind the crash screen nobody can answer a question. The recovery data stays.
  platform.onCloseRequest(async () => {
    if (useUi.getState().fatal) return 'close';
    await finishJobs();
    return project.close();
  });
  setInterval(() => {
    // Making the copy takes a moment, which would be felt in the middle of a movement.
    if (!useUi.getState().dragging) void project.autosave();
  }, AUTOSAVE_INTERVAL);
  // Work that was nearly lost comes first; until then the platform keeps a file that was opened.
  void offerRecovery().then(() => {
    let fileCame = false;
    openFromOutside(project, () => {
      fileCame = true;
    });
    offerStartScreen({
      facts: () => startFacts(useUi.getState(), fileCame),
      subscribe: (listener) => useUi.subscribe(listener),
      open: (screen) => {
        ui.openDialog(screen);
      },
    });
  });
  return project;
}

/** The view of the last model may show nothing of this one, or only a dot. */
function lookAtOther(how: Replaced): void {
  useUi.setState({ isForPrinting: false });
  const look = (viewport: Viewport) => {
    // At once, or the view would still leave room for it.
    if (!useUi.getState().isCheckingPrint) viewport.setPlate(null);
    if (how === 'opened') viewport.showAll();
    else viewport.setCamera({ ...DEFAULT_CAMERA, flat: viewport.getCamera().flat });
  };
  const { viewport } = useUi.getState();
  if (viewport) {
    look(viewport);
    return;
  }
  // A file that the program was started with may be faster than the 3D view.
  const stop = useUi.subscribe((state) => {
    if (!state.viewport) return;
    stop();
    look(state.viewport);
  });
}

/** A project that was double-clicked in the Explorer. What the user is doing right now comes first. */
function openFromOutside(project: Project, onFile: () => void): void {
  let waiting: FileRef | null = null;
  function openWhenFree() {
    const { dialog, openDialog, dragging, fatal, jobs } = useUi.getState();
    if (!waiting || dragging || fatal || dialog === 'recovery') return;
    if (jobs.some(holdsUpWindow)) return;
    const file = waiting;
    waiting = null;
    if (dialog) openDialog(null);
    void project.openFromOutside(file);
  }
  platform.onFileOpen((file) => {
    onFile();
    waiting = file;
    openWhenFree();
  });
  useUi.subscribe(openWhenFree);
}

async function offerRecovery(): Promise<void> {
  try {
    const entries = await platform.recovery.list();
    if (entries.length > 0) useUi.setState({ recoverable: entries, dialog: 'recovery' });
  } catch (error) {
    platform.log('error', `Recovery data could not be read: ${String(error)}`);
  }
}
