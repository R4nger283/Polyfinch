import type { CarryOut, Viewport } from '../../viewport';
import type { CoreSession } from '../../session';
import type { ReadMaterial } from './savedMaterials';

type Bringing = ReturnType<Viewport['bringPaint']>;
type Move = Parameters<Bringing['move']>;

interface Bringer {
  viewport: Pick<Viewport, 'bringPaint' | 'surfaceUnder'>;
  session: Pick<CoreSession, 'prepare'>;
  /** Null when it cannot be read; that has been said already then. */
  reading: Promise<ReadMaterial | null>;
  /** Like `CarryOut`; the answer comes when the command is done or was called off. */
  carryOut: (...values: Parameters<CarryOut>) => Promise<void>;
}

/**
 * Like `Viewport.bringPaint`, for a material whose file is only being read when the pull begins:
 * the model shows it as soon as it is there. Whoever lets go before that gets it a moment later.
 */
export function bringSaved({ viewport, session, reading, carryOut }: Bringer): Bringing {
  let drag: Bringing | null = null;
  let last: Move | null = null;
  let isOver = false;
  /** Goes on after the button was let go, and still needs the material. */
  let rest: Promise<void> | null = null;
  const free = () => {
    void reading.then((material) => material?.saved.free());
  };
  void reading.then((material) => {
    if (isOver || !material) return;
    drag = viewport.bringPaint(material, (...values) => {
      rest = carryOut(...values);
    });
    if (last) drag.move(...last);
  });

  function finishLater() {
    const on = last && viewport.surfaceUnder(last[0]);
    if (!on) return;
    rest = reading.then(async (material) => {
      if (!material) return;
      const command = { ...material, on };
      await carryOut(command, async (control) => {
        await session.prepare(command, control);
      });
    });
  }
  return {
    move(...values) {
      last = values;
      drag?.move(...values);
    },
    finish(modifiers) {
      isOver = true;
      if (drag) drag.finish(modifiers);
      else finishLater();
      if (rest) void rest.finally(free);
      else free();
    },
    cancel() {
      isOver = true;
      drag?.cancel();
      free();
    },
    stands: () => (drag ? drag.stands() : last !== null && viewport.surfaceUnder(last[0]) !== null),
  };
}
