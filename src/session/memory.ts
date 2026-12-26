const MB = 1024 * 1024;

/**
 * With so many bytes a worker goes after its job. What comes next in the window, showing the
 * result, needs about as much, and a new worker starts much faster than such a job is done.
 */
const LARGE = 128 * MB;
/** For everything else that goes on in the window. */
const SPARE = 128 * MB;

export const isTooMuchToKeep = (bytes: number) => bytes > LARGE;

/**
 * The memory of bytes that nobody needs any more. The garbage collector would take its time, and
 * drawing a large result needs as much right now.
 */
export function giveBack(buffer: ArrayBufferLike): void {
  (buffer as { transfer?: (length: number) => void }).transfer?.(0);
}

/**
 * Whether there will be the memory to show something that takes `needed` bytes, once the
 * `soonFree` bytes are given back. Whoever has made it asks, before the window gets it: a browser
 * that runs out of memory on the way to the screen breaks off, and the program is gone.
 *
 * Not every system says no. Some promise more than they have.
 */
export function canShow(
  needed: number,
  soonFree: number,
  take: (bytes: number) => ArrayBuffer = (bytes) => new ArrayBuffer(bytes),
): boolean {
  const more = needed + SPARE - soonFree;
  if (needed <= LARGE || more <= 0) return true;
  try {
    giveBack(take(more));
    return true;
  } catch {
    return false;
  }
}
