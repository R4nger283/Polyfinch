/**
 * Buttons that add or paint something: pulled into the 3D view, it comes along. As long as they
 * are pulled they have the attribute `data-pulled`, so that a window with them can make room.
 */
import { attachGestures, type Drag } from './gestures';

/** What comes along from such a button. */
export interface Brought extends Drag {
  /** The pointer is somewhere else, where nothing can stand: as if it had never been there. */
  leave(): void;
  /** Whether something would be different if it ended now. */
  stands(): boolean;
}

export interface Pull {
  /** Asked when the button reports a click: whether that was the end of a pull. */
  wasPulled(): boolean;
  detach(): void;
}

/** `bring`: its places are CSS pixels of the window. */
export function attachPull(button: HTMLElement, bring: () => Drag): Pull {
  let wasPulled = false;
  const nothing = () => undefined;
  const gestures = attachGestures(button, {
    grab() {
      wasPulled = false;
      return null;
    },
    drag() {
      const drag = bring();
      const release = () => {
        button.removeAttribute('data-pulled');
      };
      return {
        ...drag,
        move({ x, y }, modifiers) {
          const { left, top, width, height } = button.getBoundingClientRect();
          // A hand that slips while clicking stays on the button.
          wasPulled ||= x < 0 || y < 0 || x > width || y > height;
          button.toggleAttribute('data-pulled', wasPulled);
          drag.move({ x: x + left, y: y + top }, modifiers);
        },
        finish(modifiers) {
          release();
          drag.finish(modifiers);
        },
        cancel() {
          release();
          drag.cancel();
        },
        isClick: () => !wasPulled,
      };
    },
    // The button does by itself what a click means.
    ...{ click: nothing, doubleClick: nothing, hover: nothing },
  });
  return {
    wasPulled: () => wasPulled,
    detach() {
      gestures.detach();
    },
  };
}
