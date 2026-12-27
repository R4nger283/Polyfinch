import { spawnSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import path from 'node:path';
import { createServer } from 'vite';
import { UsageError } from './args.mjs';
import { freePort, root, toolEnv } from './process.mjs';

/** As before `npm run dev`: after a change in Rust the page must not show the old core. */
function buildCore() {
  const wasm = spawnSync(process.execPath, ['tools/ensure-wasm.mjs'], {
    cwd: root,
    env: toolEnv(),
    stdio: 'inherit',
  });
  if (wasm.status !== 0) throw new UsageError('The core could not be built (see above).');
}

/**
 * A Vite server for one tool run. It differs from `npm run dev` on purpose:
 * its own cache folder, because two servers that share one break each other's prepared
 * packages (copies of the repository may even share `node_modules`), and no file watching, so that saving a file does not reload a page under test.
 */
export async function startVite({ name, port, needsCore = true }) {
  if (needsCore) buildCore();
  const server = await createServer({
    root,
    cacheDir: path.join(root, '.vite', name),
    logLevel: 'warn',
    server: {
      port: port ?? (await freePort()),
      hmr: false,
      fs: { allow: [root, realpathSync(path.join(root, 'node_modules'))] },
      forwardConsole: false, // the callers listen to the page themselves
      watch: { ignored: ['**'] },
    },
  });
  await server.listen();
  return { url: `http://127.0.0.1:${server.config.server.port}/`, close: () => server.close() };
}
