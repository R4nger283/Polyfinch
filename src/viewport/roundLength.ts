/** The nearest one of 1, 2, 5, 10, 20, 50… to a length above 0: easy to read and to change. */
export function roundLength(length: number): number {
  const power = 10 ** Math.floor(Math.log10(length));
  const digit = length / power;
  // Nearest is meant as with a zoom: 3.1 is as far from 2 as it is from 5.
  const nearest =
    digit < Math.sqrt(2) ? 1 : digit < Math.sqrt(10) ? 2 : digit < Math.sqrt(50) ? 5 : 10;
  return Number((nearest * power).toPrecision(1));
}
