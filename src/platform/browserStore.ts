/** What stands in for the disk when the app runs in a browser. Values are copied, not shared. */
export interface KeyValueStore {
  get(key: string): Promise<unknown>;
  set(key: string, value: unknown): Promise<void>;
  /** The keys that begin with `prefix`, sorted. */
  keys(prefix: string): Promise<string[]>;
  /** Deletes every key that begins with `prefix`. */
  deleteAll(prefix: string): Promise<void>;
}

export function createMemoryStore(): KeyValueStore {
  const items = new Map<string, unknown>();
  const keys = (prefix: string) => [...items.keys()].filter((key) => key.startsWith(prefix)).sort();
  return {
    get: (key) => Promise.resolve(structuredClone(items.get(key))),
    set: (key, value) => {
      items.set(key, structuredClone(value));
      return Promise.resolve();
    },
    keys: (prefix) => Promise.resolve(keys(prefix)),
    deleteAll: (prefix) => {
      for (const key of keys(prefix)) items.delete(key);
      return Promise.resolve();
    },
  };
}

const TABLE = 'items';

/** Survives a reload. When the browser blocks its database, the page's memory has to do. */
export function createIndexedDbStore(name: string): KeyValueStore {
  let opened: Promise<IDBDatabase | null> | undefined;
  const memory = createMemoryStore();

  function open(): Promise<IDBDatabase | null> {
    return new Promise((resolve) => {
      try {
        const request = indexedDB.open(name, 1);
        request.onupgradeneeded = () => void request.result.createObjectStore(TABLE);
        request.onsuccess = () => {
          resolve(request.result);
        };
        request.onerror = () => {
          resolve(null);
        };
      } catch {
        resolve(null);
      }
    });
  }

  async function run(
    mode: IDBTransactionMode,
    action: (table: IDBObjectStore) => IDBRequest,
    otherwise: () => Promise<unknown>,
  ): Promise<unknown> {
    opened ??= open();
    const database = await opened;
    if (!database) return otherwise();
    return new Promise((resolve, reject) => {
      const transaction = database.transaction(TABLE, mode);
      const request = action(transaction.objectStore(TABLE));
      transaction.oncomplete = () => {
        resolve(request.result);
      };
      // Also when the disk is full: that shows only at the end of the transaction.
      transaction.onabort = () => {
        reject(transaction.error ?? new Error('The browser gave up a database transaction'));
      };
    });
  }

  const startingWith = (prefix: string) => IDBKeyRange.bound(prefix, `${prefix}\uffff`);
  return {
    get: (key) =>
      run(
        'readonly',
        (table) => table.get(key),
        () => memory.get(key),
      ),
    set: async (key, value) => {
      await run(
        'readwrite',
        (table) => table.put(value, key),
        () => memory.set(key, value),
      );
    },
    keys: async (prefix) => {
      const keys = await run(
        'readonly',
        (table) => table.getAllKeys(startingWith(prefix)),
        () => memory.keys(prefix),
      );
      return keys as string[];
    },
    deleteAll: async (prefix) => {
      await run(
        'readwrite',
        (table) => table.delete(startingWith(prefix)),
        () => memory.deleteAll(prefix),
      );
    },
  };
}
