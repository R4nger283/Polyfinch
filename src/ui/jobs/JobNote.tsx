import { useTranslation } from 'react-i18next';
import { JobProgress } from './JobProgress';
import type { RunningJob } from './withJob';

/** For the strip at the bottom: why an object does not look as its effects say yet. */
export function CalculatingNote() {
  const { t } = useTranslation();
  return (
    <div data-tutorial-id="job.calculating" className="flex min-w-0 items-center gap-3">
      <span className="truncate font-medium">{t('job.calculating')}</span>
      <JobProgress part={null} className="w-40 shrink-0" />
    </div>
  );
}

/** For the strip at the bottom: a file that is being written while the user goes on. */
export function JobNote({ job }: { job: RunningJob }) {
  const { t } = useTranslation();
  const { cancel } = job;
  return (
    <div data-tutorial-id="job.note" className="flex min-w-0 items-center gap-3">
      <span className="truncate font-medium">{t(`job.${job.kind}`, { name: job.name })}</span>
      <JobProgress part={job.part} className="w-40 shrink-0" />
      {cancel && (
        <button
          type="button"
          data-tutorial-id="job.cancel"
          onClick={() => {
            cancel();
          }}
          className="button shrink-0"
        >
          {t('job.cancel')}
        </button>
      )}
    </div>
  );
}
