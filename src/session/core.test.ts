import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';

/** The section of a WebAssembly file that holds the functions. */
const CODE = 10;

/** How long each function of a WebAssembly file is, in bytes. */
function lengthsOfFunctions(file: Uint8Array): number[] {
  let at = 8;
  const number = () => {
    let value = 0;
    for (let shift = 0; ; shift += 7) {
      const byte = file[at++] ?? 0;
      value += (byte & 127) * 2 ** shift;
      if (byte < 128) return value;
    }
  };
  while (at < file.length) {
    const section = file[at++];
    const end = number() + at;
    if (section === CODE) {
      return Array.from({ length: number() }, () => {
        const length = number();
        at += length;
        return length;
      });
    }
    at = end;
  }
  return [];
}

it('has no function that takes the browser long to compile', () => {
  const lengths = lengthsOfFunctions(readFileSync('crates/core-wasm/pkg/polyfinch_core_bg.wasm'));
  expect(lengths.length).toBeGreaterThan(1000);
  // About 1 ms and 0.3 MB per KB: `wasm-opt` in crates/core-wasm/Cargo.toml.
  expect(Math.max(...lengths)).toBeLessThan(100 * 1024);
});
