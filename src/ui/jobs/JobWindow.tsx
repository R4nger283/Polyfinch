import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Dialog } from '../components/Dialog';
import { useUi } from '../state/store';
import { JobProgress } from './JobProgress';
import { holdsUpWindow, type RunningJob } from './withJob';

/** Covers everything while a file is being read, and becomes visible when that takes long. */
export function JobWindow() {
  const job = useUi((state) => state.jobs.find(holdsUpWindow));
  return job ? <Waiting key={job.id} job={job} /> : null;
}

function Waiting({ job }: { job: RunningJob }) {
  const { t } = useTranslation();
  const [focused] = useState(() => document.activeElement);
  useEffect(
    () => () => {
      // Whoever changes a choice that reads the file again wants to go on from there.
      if (focused instanceof HTMLElement && focused.isConnected) focused.focus();
    },
    [focused],
  );
  const cancel = () => {
    job.cancel?.();
  };
  return (
    <Dialog
      late
      tutorialId="dialog.job"
      title={t(`job.${job.kind}`, { name: job.name })}
      onClose={cancel}
      actions={
        <button type="button" data-tutorial-id="job.cancel" onClick={cancel} className="button">
          {t('job.cancel')}
        </button>
      }
    >
      <JobProgress part={job.part} />
    </Dialog>
  );
}
