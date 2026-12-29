/** What lessons call the objects that are there when they begin, in the order of the scene list. */

/** Whatever comes after these has no name; nobody could tell so many apart in a lesson. */
const MOST = 20;

/** `@start` is the first object, `@start-2` the second one. */
export const startNames: readonly string[] = Array.from({ length: MOST }, (_, index) =>
  index === 0 ? 'start' : `start-${String(index + 1)}`,
);
