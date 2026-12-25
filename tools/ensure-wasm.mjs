// Runs before `npm run dev` (and so before `npm run tauri dev`), and for the e2e tests:
// builds the WASM core when it is missing, older than the Rust sources, or left behind by
// `npm run build` (a user build, without the devtools that the tests need). One command then
// always opens the current program.
import { spawnSync } from 'node:child_process';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const SOURCES = [
  'crates/core',
  'crates/core-wasm',
  'Cargo.toml',
  'Cargo.lock',
  'rust-toolchain.toml',
];
const PACKAGE = join(root, 'crates/core-wasm/pkg');

function newest(path) {
  const info = statSync(path);
  if (!info.isDirectory()) return /\.(rs|toml|lock)$/.test(path) ? info.mtimeMs : 0;
  return readdirSync(path)
    .filter((name) => name !== 'pkg' && name !== 'target')
    .reduce((latest, name) => Math.max(latest, newest(join(path, name))), 0);
}

function reasonToBuild() {
  const wasm = statSync(join(PACKAGE, 'polyfinch_core_bg.wasm'), { throwIfNoEntry: false });
  if (!wasm) return 'There is no WASM core yet';
  if (wasm.mtimeMs < Math.max(...SOURCES.map((path) => newest(join(root, path))))) {
    return 'The Rust core has changed';
  }
  const types = readFileSync(join(PACKAGE, 'polyfinch_core.d.ts'), 'utf8');
  return types.includes('loadTestGrid') ? null : 'The WASM core lacks the test tools';
}

const reason = reasonToBuild();
if (!reason) process.exit(0);

console.log(`${reason}; building it…`);
// A single command string: npm is a .cmd file on Windows and needs the shell.
const { status } = spawnSync('npm run wasm:quick', { cwd: root, stdio: 'inherit', shell: true });
if (status !== 0) console.error('The WASM core could not be built. Details: npm run wasm:quick');
process.exit(status ?? 1);
