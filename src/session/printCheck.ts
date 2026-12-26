import type { PrintReport } from './types';

/** Whether the model can be printed in 3D, and what shows where it cannot. */
export interface PrintCheck {
  report: PrintReport;
  /** Two ends each, in the world. */
  lines: Float32Array;
  /** Three corners each, in the world. */
  triangles: Float32Array;
}

/** What `checkPrint` in `crates/core-wasm` answers; how it is built stands there. */
export function parsePrintCheck(bytes: Uint8Array): PrintCheck {
  const { buffer, byteOffset, byteLength } = bytes;
  const [length = 0, lineCount = 0, triangleCount = 0] = new Uint32Array(buffer, byteOffset, 3);
  const report = 3 * 4;
  const lines = report + length;
  const triangles = lines + lineCount * 6 * 4;
  const end = triangles + triangleCount * 9 * 4;
  if (end !== byteLength) throw new Error(`${String(byteLength)} bytes instead of ${String(end)}`);
  return {
    report: JSON.parse(new TextDecoder().decode(bytes.subarray(report, lines))) as PrintReport,
    lines: new Float32Array(buffer, byteOffset + lines, lineCount * 6),
    triangles: new Float32Array(buffer, byteOffset + triangles, triangleCount * 9),
  };
}
