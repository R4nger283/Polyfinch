import {
  Item,
  Portal,
  Separator,
  Sub,
  SubContent,
  SubTrigger,
} from '@radix-ui/react-dropdown-menu';
import { ChevronRight, History } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { platform, type RecentFile } from '../../platform';
import { ToolMenu } from '../layout/ToolMenu';
import type { ToolContext } from '../tools/registry';
import { documentName } from './project';

const groups = [
  ['newFile', 'newPrint', 'openFile'],
  ['save', 'saveAs'],
  ['importFile', 'addPicture'],
  ['printCheck', 'exportFile'],
];

export function FileMenu({ context }: { context: ToolContext | null }) {
  return (
    <ToolMenu name="file" groups={groups} context={context}>
      <Separator className="menu-line" />
      <RecentFiles context={context} />
    </ToolMenu>
  );
}

/** Lives only while the menu is open, so the list is always fresh. */
function RecentFiles({ context }: { context: ToolContext | null }) {
  const { t } = useTranslation();
  const [files, setFiles] = useState<readonly RecentFile[]>([]);
  useEffect(() => {
    let isOpen = true;
    platform.recentFiles.list().then(
      (list) => {
        if (isOpen) setFiles(list);
      },
      (error: unknown) => {
        platform.log('warn', `Recent files could not be read: ${String(error)}`);
      },
    );
    return () => {
      isOpen = false;
    };
  }, []);
  return (
    <Sub>
      <SubTrigger
        data-tutorial-id="menuItem.recentFiles"
        disabled={files.length === 0}
        className="menu-item"
      >
        <History size={18} aria-hidden />
        <span className="grow">{t('project.recent.name')}</span>
        <ChevronRight size={16} aria-hidden className="text-soft" />
      </SubTrigger>
      <Portal>
        <SubContent sideOffset={4} collisionPadding={8} className="menu max-w-96">
          {files.slice(0, 10).map(({ file, state }) => (
            <Item
              key={file.id}
              data-tutorial-id="recentFile"
              onSelect={() => {
                if (state === 'missing') void platform.recentFiles.remove(file);
                void context?.project.openFile(file);
              }}
              className="menu-item"
            >
              <span className="flex min-w-0 grow flex-col py-1">
                <span className="truncate">{documentName(file.name)}</span>
                {(file.path || state === 'missing') && (
                  <span className="truncate text-small text-soft">
                    {state === 'missing' ? t('project.recent.missing') : file.path}
                  </span>
                )}
              </span>
            </Item>
          ))}
        </SubContent>
      </Portal>
    </Sub>
  );
}
