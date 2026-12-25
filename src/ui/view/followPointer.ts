/** Which frames are left out, counted from where the pointer starts moving or goes on after a stop. */
const LEFT_OUT = [3, 10, 25];

/**
 * For what is drawn next to the pointer: `draw` is called right away instead of by React, which
 * would be a frame later.
 *
 * After one frame that took too long, the browser shows everything a frame late, and goes on like
 * that until there is a frame in which nothing changes. While something follows the pointer there
 * is none, so this leaves some out. One would do if the beginning were not slow now and then.
 */
export function followPointer<Value>(draw: (value: Value) => void) {
  let frame = 0;
  let count = 0;
  let hasMoved = false;
  let latest: { value: Value } | null = null;

  // Runs until the end, also while the pointer rests: waking up again would be such a slow frame.
  const next = () => {
    frame = requestAnimationFrame(next);
    if (!hasMoved && latest) {
      draw(latest.value);
      latest = null;
    }
    count = hasMoved ? count + 1 : 0;
    hasMoved = false;
  };
  return {
    move(value: Value) {
      hasMoved = true;
      latest = LEFT_OUT.includes(count + 1) ? { value } : null;
      if (!latest) draw(value);
      if (!frame) frame = requestAnimationFrame(next);
    },
    end() {
      cancelAnimationFrame(frame);
      [frame, count, hasMoved, latest] = [0, 0, false, null];
    },
  };
}
