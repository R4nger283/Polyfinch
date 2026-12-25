import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { programVersion } from './version';

it('is the one of the desktop program', () => {
  const manifest = readFileSync(new URL('../../../Cargo.toml', import.meta.url), 'utf8');
  expect(/\[workspace\.package\]\s+version = "(.+?)"/.exec(manifest)?.[1]).toBe(programVersion);
});
