import { useTranslation } from 'react-i18next';

interface JobProgressProps {
  /** From 0 to 1. Null moves to and fro, because nobody knows how much there is to do. */
  part: number | null;
  className?: string;
}

export function JobProgress({ part, className = '' }: JobProgressProps) {
  const { t } = useTranslation();
  return (
    <progress
      data-tutorial-id="job.progress"
      aria-label={t('job.progress')}
      max={1}
      {...(part === null ? {} : { value: part })}
      className={`job-progress ${className}`}
    />
  );
}
