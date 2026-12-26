import { beginPrint } from '../printing/newPrint';
import type { Project } from '../project/project';
import { RecoveryDialog } from '../project/RecoveryDialog';
import { UnsavedDialog } from '../project/UnsavedDialog';
import { AboutDialog } from '../help/AboutDialog';
import { LicencesDialog } from '../help/LicencesDialog';
import { ReportDialog } from '../help/ReportDialog';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import type { LessonCard, LessonProgress } from '../welcome/startScreen';
import { FirstStartDialog } from '../welcome/FirstStartDialog';
import { WelcomeDialog } from '../welcome/WelcomeDialog';
import { ExportDialog } from '../transfer/ExportDialog';
import { ImportDialog } from '../transfer/ImportDialog';
import { CommandSearch } from './CommandSearch';
import { SettingsDialog } from './SettingsDialog';
import { ShortcutsDialog } from './ShortcutsDialog';

interface DialogsProps {
  context: ToolContext | null;
  project: Project;
  lessons: readonly LessonCard[];
  progress: LessonProgress;
  onLesson: (id: string, from: 'beginning' | 'whereLeft') => void;
}

/** The one window that is open in front of the program, if any. */
export function Dialogs({ context, project, lessons, progress, onLesson }: DialogsProps) {
  const showWelcome = useUi((state) => state.settings.showWelcome);
  const changeSettings = useUi((state) => state.changeSettings);
  const openDialog = useUi((state) => state.openDialog);
  const dialog = useUi((state) => state.dialog);
  const isAsked = useUi((state) => state.unsavedQuestion !== null);
  const imported = useUi((state) => state.imported);
  // It holds up whatever wants to go on, so it comes first.
  if (isAsked) return <UnsavedDialog />;
  switch (dialog) {
    case 'commands':
      return <CommandSearch context={context} />;
    case 'settings':
      return <SettingsDialog />;
    case 'shortcuts':
      return <ShortcutsDialog />;
    case 'import':
      return context && imported && <ImportDialog context={context} review={imported} />;
    case 'export':
      return context && <ExportDialog context={context} />;
    case 'recovery':
      return <RecoveryDialog project={project} />;
    case 'firstStart':
      return (
        <FirstStartDialog
          onDone={() => {
            changeSettings({ introduced: true });
            openDialog('welcome');
          }}
        />
      );
    case 'welcome':
      return (
        <WelcomeDialog
          {...{ lessons, progress, project, onLesson }}
          showAtStart={showWelcome}
          onShowAtStart={(show) => {
            changeSettings({ showWelcome: show });
          }}
          onPrint={async () => {
            if (context) await beginPrint(context);
          }}
          onQuestions={() => {
            openDialog('firstStart');
          }}
          onClose={() => {
            openDialog(null);
          }}
        />
      );
    case 'about':
      return <AboutDialog />;
    case 'licences':
      return <LicencesDialog />;
    case 'report':
      return (
        <ReportDialog
          onClose={() => {
            openDialog(null);
          }}
        />
      );
    // The lessons bring their list along.
    case 'lessons':
    case null:
      return null;
  }
}
