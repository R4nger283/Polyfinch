import type { GuideLayerProps, OpenGuide } from '../ui/guide';
import { useUi } from '../ui/state/store';
import { usableTool } from '../ui/tools/useEditing';
import { isAreaTool } from '../viewport';
import { LessonLayer, openTutorial } from './index';
import { createRecorder } from './recorder/log';
import { whoTeaches } from './taught';
import { RecorderLayer } from './ui/RecorderLayer';

/** The lessons as the interface wants to have them; `src/main.tsx` brings the two together. */
export const openGuide: OpenGuide = (options) => {
  const tutorial = openTutorial(options);
  const { session } = options;
  const recorder = createRecorder(session, () => {
    const { activeTool } = useUi.getState();
    const tool = usableTool(activeTool, session.editInfo() !== null);
    // An outline and the brush are ways to select.
    return tool === null || isAreaTool(tool) ? 'select' : tool;
  });
  const Layer = (props: GuideLayerProps) => (
    <>
      <LessonLayer tutorial={tutorial} session={session} {...props} />
      <RecorderLayer recorder={recorder} tutorial={tutorial} />
    </>
  );
  return { ...tutorial, lessonFor: whoTeaches(tutorial.lessons), Layer };
};
