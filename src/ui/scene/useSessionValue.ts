import { useMemo, useSyncExternalStore } from 'react';
import type { CoreSession, GroupInfo, ObjectInfo } from '../../session';
import { listedObjects } from './steady';

/**
 * Reads something from the core once per document revision; nothing is kept in our own store.
 * `read` must be the same function on every render, so define it outside the component.
 */
export function useSessionValue<T>(session: CoreSession, read: (session: CoreSession) => T): T {
  const source = useMemo(() => createSource(session, read), [session, read]);
  return useSyncExternalStore(source.subscribe, source.read);
}

const readObjects = (session: CoreSession): readonly ObjectInfo[] => session.objects();

export function useSceneObjects(session: CoreSession): readonly ObjectInfo[] {
  return useSessionValue(session, readObjects);
}

/** For what shows names and the like, but no places and sizes: see `listedObjects`. */
export function useListedObjects(session: CoreSession): readonly ObjectInfo[] {
  return useSessionValue(session, listedObjects);
}

const readGroups = (session: CoreSession): readonly GroupInfo[] => session.groups();

export function useSceneGroups(session: CoreSession): readonly GroupInfo[] {
  return useSessionValue(session, readGroups);
}

function createSource<T>(session: CoreSession, read: (session: CoreSession) => T) {
  // React asks for the value on every render and needs the same one while nothing changed.
  let known: { revision: number; value: T } | undefined;
  return {
    subscribe: (onChange: () => void) => session.subscribe(onChange),
    read: () => {
      if (known?.revision !== session.revision) {
        known = { revision: session.revision, value: read(session) };
      }
      return known.value;
    },
  };
}
