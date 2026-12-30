/** Runs in a thread of its own, for one picture: see `fitPicture.ts`. */
import { remakePicture, TO_READ, type PictureJob } from './decode';

// The type of `self` would be that of a window.
const scope = self as unknown as {
  postMessage(file: Uint8Array | null, transfer?: Transferable[]): void;
  onmessage: ((event: MessageEvent<PictureJob>) => void) | null;
};

async function remake(job: PictureJob): Promise<Uint8Array<ArrayBuffer>> {
  const canvas = new OffscreenCanvas(1, 1);
  return remakePicture(job, {
    canvas,
    pen: canvas.getContext('2d', TO_READ),
    write: (type, quality) => canvas.convertToBlob({ type, quality }),
  });
}

scope.onmessage = ({ data: job }) => {
  remake(job).then(
    (file) => {
      scope.postMessage(file, [file.buffer]);
    },
    // The window tries it itself, and says what is wrong.
    () => {
      scope.postMessage(null);
    },
  );
};
