import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { platform, PlatformError, type FileErrorCode } from '../../platform';
import { Dialog } from '../components/Dialog';
import type { FatalProblem } from '../errors/classify';
import { fileErrorText } from '../i18n';
import { localDay, reportFacts, reportText, type ReportFacts } from './report';

interface ReportDialogProps {
  /** On the crash screen: what has happened. */
  problem?: FatalProblem;
  onClose: () => void;
}

type Result = { name: string } | { code: FileErrorCode };

/** Shows the report before it becomes a file. The file is all there is: nothing is sent. */
export function ReportDialog({ problem, onClose }: ReportDialogProps) {
  const { t } = useTranslation();
  const facts = useFacts(problem ?? null);
  const [result, setResult] = useState<Result | null>(null);
  const text = facts && reportText(t, facts);

  async function save(contents: string) {
    setResult(null);
    try {
      const file = await platform.chooseSavePlace({
        title: t('tool.report.name'),
        filters: [{ label: t('report.fileKind'), extensions: ['txt'] }],
        suggestedName: t('report.fileName', { date: localDay(new Date()) }),
      });
      if (!file) return;
      await platform.saveFile(file, new TextEncoder().encode(contents));
      setResult({ name: file.name });
    } catch (error) {
      platform.log('error', `The report could not be saved: ${String(error)}`);
      setResult({ code: error instanceof PlatformError ? error.code : 'file.failed' });
    }
  }

  return (
    <Dialog
      tutorialId="dialog.report"
      title={t('report.title')}
      description={t('report.description')}
      onClose={onClose}
      wide
      actions={
        <>
          {result && (
            <p
              role={'code' in result ? 'alert' : 'status'}
              data-tutorial-id="report.result"
              className="mr-auto min-w-0 self-center text-soft"
            >
              {'code' in result ? fileErrorText(t, result.code) : t('report.saved', result)}
            </p>
          )}
          <button
            type="button"
            data-tutorial-id="report.save"
            disabled={!text}
            onClick={() => {
              if (text) void save(text);
            }}
            className="button button-main"
          >
            {t('report.save')}
          </button>
        </>
      }
    >
      <p className="mb-3 text-soft">{t('report.leftOut')}</p>
      <pre
        // Can be scrolled with the keyboard as well.
        tabIndex={0}
        aria-label={t('report.contents')}
        aria-busy={!text}
        data-tutorial-id="report.text"
        className="h-80 overflow-y-auto rounded-lg bg-bench p-3 text-small whitespace-pre-wrap break-words select-text"
      >
        {text ?? t('report.collecting')}
      </pre>
    </Dialog>
  );
}

/** Null until everything is there. */
function useFacts(problem: FatalProblem | null): ReportFacts | null {
  const [facts, setFacts] = useState<ReportFacts | null>(null);
  useEffect(() => {
    let isOpen = true;
    void reportFacts(problem).then((found) => {
      if (isOpen) setFacts(found);
    });
    return () => {
      isOpen = false;
    };
  }, [problem]);
  return facts;
}
