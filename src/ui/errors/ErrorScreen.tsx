import { Bug, RotateCcw, TriangleAlert } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { isWindows } from '../../platform';
import { ReportDialog } from '../help/ReportDialog';
import type { TextKey } from '../i18n';
import type { FatalKind, FatalProblem } from './classify';

const steps: Record<FatalKind, readonly TextKey[]> = {
  gpu: [
    isWindows() ? 'error.gpu.step1' : 'error.gpu.step1Elsewhere',
    'error.gpu.step2',
    'error.gpu.step3',
  ],
  start: ['error.start.step1', 'error.start.step2', 'error.start.step3'],
  crash: ['error.crash.step1', 'error.crash.step2'],
  unexpected: ['error.unexpected.step1', 'error.unexpected.step2'],
};

const bodies: Record<FatalKind, TextKey> = {
  gpu: 'error.gpu.body',
  start: 'error.core.loadFailed',
  crash: 'error.core.crashed',
  unexpected: 'error.unexpected.body',
};

export function ErrorScreen({ problem }: { problem: FatalProblem }) {
  const { t } = useTranslation();
  const [isReporting, setReporting] = useState(false);
  return (
    <main data-tutorial-id="screen.error" className="h-full overflow-y-auto bg-bench">
      <div className="mx-auto flex min-h-full max-w-2xl flex-col justify-center gap-6 px-8 py-10">
        <div role="alert" className="flex flex-col gap-3">
          <TriangleAlert size={36} aria-hidden className="text-accent" />
          <h1 className="text-title font-semibold text-balance">
            {t(`error.${problem.kind}.title`)}
          </h1>
          <p className="max-w-prose text-body text-soft">{t(bodies[problem.kind])}</p>
        </div>
        <section className="rounded-xl bg-panel p-5">
          <h2 className="mb-3 text-body font-semibold">{t('error.whatToDo')}</h2>
          <ol className="flex list-decimal flex-col gap-2 pl-5 text-body marker:text-soft">
            {steps[problem.kind].map((key) => (
              <li key={key}>{t(key)}</li>
            ))}
          </ol>
        </section>
        <div className="flex flex-wrap gap-3">
          <button
            type="button"
            autoFocus
            onClick={() => {
              window.location.reload();
            }}
            className="flex min-h-10 items-center gap-2 rounded-lg bg-accent px-5 text-body font-semibold text-on-accent hover:bg-accent-strong"
          >
            <RotateCcw size={18} aria-hidden />
            {t('error.retry')}
          </button>
          <button
            type="button"
            data-tutorial-id="error.report"
            onClick={() => {
              setReporting(true);
            }}
            className="button flex min-h-10 items-center gap-2"
          >
            <Bug size={18} aria-hidden />
            {t('tool.report.name')}
          </button>
        </div>
        <details className="text-small text-soft">
          <summary className="min-h-8 cursor-pointer content-center">{t('error.details')}</summary>
          <pre className="mt-2 rounded-lg bg-panel p-3 whitespace-pre-wrap select-text">
            {problem.detail}
          </pre>
        </details>
      </div>
      {isReporting && (
        <ReportDialog
          problem={problem}
          onClose={() => {
            setReporting(false);
          }}
        />
      )}
    </main>
  );
}
