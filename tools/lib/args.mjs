import { parseArgs } from 'node:util';

/** A mistake in how a tool was called; shown without a stack trace. */
export class UsageError extends Error {}

/** `parseArgs` with readable messages. */
export function readArgs(options, { allowPositionals = false, args = process.argv.slice(2) } = {}) {
  try {
    return parseArgs({ args, options, allowPositionals });
  } catch (error) {
    const known = Object.keys(options).map((name) => `--${name}`);
    throw new UsageError(`Unknown option (${error.message}). Known: ${known.join(' ')}`);
  }
}

export function oneOf(name, value, allowed) {
  if (value === undefined || allowed.includes(value)) return value;
  throw new UsageError(`--${name} "${value}" is not possible. Choices: ${allowed.join(', ')}`);
}

export function readSize(value) {
  const match = /^(\d{2,5})x(\d{2,5})$/i.exec(value);
  if (!match) throw new UsageError(`--size "${value}" is not possible. Example: --size 1280x720`);
  return { width: Number(match[1]), height: Number(match[2]) };
}

/** Runs a tool's `main` and turns its outcome into an exit code: 0 good, 1 failed, 2 called wrongly. */
export async function runTool(main) {
  try {
    process.exitCode = (await main()) ? 0 : 1;
  } catch (error) {
    if (error instanceof UsageError) {
      console.error(error.message);
      process.exitCode = 2;
    } else {
      console.error(error);
      process.exitCode = 1;
    }
  }
}
