import { Download } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { platform } from '../../platform';
import { holdsUpWindow } from '../jobs/withJob';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import { takeDroppedFiles } from './importing';

/** Files can be dropped anywhere on the window; it says so while they are held over it. */
export function DropZone({ context }: { context: ToolContext | null }) {
  const { t } = useTranslation();
  const [isOver, setIsOver] = useState(false);
  useEffect(() => {
    if (!context) return;
    return platform.onFileDrop({
      onHover: setIsOver,
      onDrop(files, place) {
        const { dialog, unsavedQuestion, dragging, jobs } = useUi.getState();
        // A question in front of the program comes first.
        if (dialog || unsavedQuestion || dragging || jobs.some(holdsUpWindow)) return;
        void takeDroppedFiles(context, files, place);
      },
    });
  }, [context]);
  if (!isOver) return null;
  return (
    <div data-tutorial-id="dropZone" className="drop-zone">
      <p className="flex items-center gap-3 rounded-xl bg-panel px-6 py-4 text-mode font-semibold">
        <Download size={24} aria-hidden />
        {t('import.drop')}
      </p>
    </div>
  );
}
