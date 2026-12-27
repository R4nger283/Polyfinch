import { useEffect, useRef, type MouseEvent, type RefObject } from 'react';
import { attachPull, type Pull } from '../../viewport';
import { closeShapes } from './newShapes';
import type { ToolContext, ToolDefinition } from './registry';

/**
 * Buttons that add a shape can also be pulled into the 3D view, onto the place where it shall
 * stand. The answer says whether a click was only the end of such a pull.
 */
export function usePull(
  button: RefObject<HTMLButtonElement | null>,
  { shape }: ToolDefinition,
  context: ToolContext | null,
): (click: MouseEvent) => boolean {
  const pull = useRef<Pull | null>(null);
  useEffect(() => {
    if (!button.current || !shape || !context) return;
    const attached = attachPull(button.current, () => {
      const drag = context.viewport.bring(shape(context));
      return {
        ...drag,
        finish(modifiers) {
          const isThere = drag.stands();
          drag.finish(modifiers);
          if (isThere) closeShapes();
        },
      };
    });
    pull.current = attached;
    return () => {
      pull.current = null;
      attached.detach();
    };
  }, [button, shape, context]);
  // Without `detail` it comes from the keyboard, which presses nothing that could be pulled.
  return ({ detail }) => detail > 0 && (pull.current?.wasPulled() ?? false);
}
