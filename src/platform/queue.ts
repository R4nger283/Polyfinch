type Action<T> = () => Promise<T>;

/** Runs actions with the same key one after another; one that fails does not stop the next. */
export function createQueues(): <T>(key: string, action: Action<T>) => Promise<T> {
  const last = new Map<string, Promise<unknown>>();
  return (key, action) => {
    const before = last.get(key) ?? Promise.resolve();
    const result = before.then(action, action);
    last.set(key, result);
    const forget = () => {
      if (last.get(key) === result) last.delete(key);
    };
    result.then(forget, forget);
    return result;
  };
}
