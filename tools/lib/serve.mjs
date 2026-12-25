// Vite for the Playwright tests: node tools/lib/serve.mjs --port 5331
import { readArgs, runTool, UsageError } from './args.mjs';
import { startVite } from './vite-server.mjs';

await runTool(async () => {
  const { values } = readArgs({
    port: { type: 'string' },
    name: { type: 'string', default: 'serve' },
  });
  const port = Number(values.port);
  if (!Number.isInteger(port) || port <= 0) throw new UsageError('Needed: --port 5331');
  const { url } = await startVite({ name: values.name, port });
  console.log(`Ready: ${url}`);
  return true;
});
