import { Activity, memo, useState } from 'react';
import type { CoreSession, ObjectInfo } from '../../session';
import type { ToolContext } from '../tools/registry';
import { ObjectProperties } from './ObjectProperties';

const Properties = memo(ObjectProperties);

interface ReadyPropertiesProps {
  session: CoreSession;
  context: ToolContext | null;
  /** What is selected; null for nothing. */
  selected: ObjectInfo | null;
  /** All that there are. */
  objects: readonly ObjectInfo[];
}

/**
 * The properties of the selected object. To make their dozens of buttons takes longer than a frame,
 * and one would feel it with each click. So they are made when there is time for it, for any object,
 * and only hidden while nothing is selected.
 */
export function ReadyProperties({ session, context, selected, objects }: ReadyPropertiesProps) {
  const [last, setLast] = useState(selected);
  const isLastThere = objects.some(({ id }) => id === last?.id);
  // While they are hidden they may be out of date, but nothing in them is about what is gone.
  const shown = selected ?? (isLastThere ? last : (objects.find(({ image }) => !image) ?? null));
  if (shown !== last) setLast(shown);
  if (!shown) return null;
  return (
    <Activity mode={selected ? 'visible' : 'hidden'}>
      <Properties {...{ session, context }} object={shown} />
    </Activity>
  );
}
