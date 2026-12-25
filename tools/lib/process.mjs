import { spawn, spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { createServer } from 'node:net';
import { homedir } from 'node:os';
import path from 'node:path';

export const root = path.resolve(import.meta.dirname, '../..');
export const isWindows = process.platform === 'win32';

/** Terminals opened before Rust was installed do not have cargo on their PATH; add it ourselves. */
export function toolEnv(extra = {}) {
  const env = { ...process.env, ...extra };
  // A plain object is case-sensitive, but Windows calls the variable `Path`.
  const key = Object.keys(env).find((name) => name.toUpperCase() === 'PATH') ?? 'PATH';
  env[key] = [env[key], path.join(homedir(), '.cargo', 'bin')].filter(Boolean).join(path.delimiter);
  return env;
}

/** Path of a package's own script. Running it with node avoids `.cmd` shims, which need a shell. */
export const packageBin = (file) => path.join(root, 'node_modules', file);

/** `npm` is a `.cmd` file on Windows, which Node refuses to spawn without a shell. */
export function npmCommand(args) {
  const candidates = [
    process.env.npm_execpath,
    path.join(path.dirname(process.execPath), 'node_modules', 'npm', 'bin', 'npm-cli.js'),
  ];
  const cli = candidates.find((file) => file?.endsWith('.js') && existsSync(file));
  return cli ? [process.execPath, cli, ...args] : ['npm', ...args];
}

const running = new Set();

/** Starts a command whose process tree is closed when this script ends, however it ends. */
export function start(command, { env = {}, ...options } = {}) {
  const [file, ...args] = command;
  const child = spawn(file, args, {
    cwd: root,
    env: toolEnv(env),
    stdio: ['ignore', 'pipe', 'pipe'],
    detached: !isWindows, // its own process group, so that killTree can reach the children
    windowsHide: true,
    ...options,
  });
  running.add(child);
  child.once('close', () => running.delete(child));
  child.once('error', () => running.delete(child));
  return child;
}

/** Runs a command to its end and collects everything it printed, in order. */
export function run(command, options) {
  return new Promise((resolve) => {
    const child = start(command, options);
    const chunks = [];
    child.stdout.on('data', (chunk) => chunks.push(chunk));
    child.stderr.on('data', (chunk) => chunks.push(chunk));
    child.once('error', (error) => {
      const reason =
        error.code === 'ENOENT' ? `"${command[0]}" was not found: is it installed?` : error.message;
      resolve({ ok: false, output: `The command could not be started: ${reason}` });
    });
    child.once('close', (code) =>
      resolve({ ok: code === 0, output: Buffer.concat(chunks).toString('utf8') }),
    );
  });
}

/** Closes a process and everything it started. Always by PID, never by name. */
export function killTree(pid) {
  if (isWindows) {
    spawnSync('taskkill', ['/PID', String(pid), '/T', '/F'], { windowsHide: true });
    return;
  }
  try {
    process.kill(-pid, 'SIGKILL');
  } catch {
    // Already gone.
  }
}

export function killStarted() {
  for (const child of running) if (child.pid) killTree(child.pid);
  running.clear();
}

for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) {
  process.on(signal, () => {
    killStarted();
    process.exit(130);
  });
}
process.on('exit', killStarted);

export function isPortFree(port) {
  return new Promise((resolve) => {
    const probe = createServer();
    probe.once('error', () => resolve(false));
    probe.listen(port, '127.0.0.1', () => probe.close(() => resolve(true)));
  });
}

export function freePort() {
  return new Promise((resolve, reject) => {
    const probe = createServer();
    probe.once('error', reject);
    probe.listen(0, '127.0.0.1', () => {
      const { port } = probe.address();
      probe.close(() => resolve(port));
    });
  });
}

/** `1.2 s` or `3 min 05 s`. */
export function formatDuration(ms) {
  const seconds = ms / 1000;
  if (seconds < 60) {
    const digits = { minimumFractionDigits: 1, maximumFractionDigits: 1 };
    return `${seconds.toLocaleString('en-US', digits)} s`;
  }
  const whole = Math.round(seconds);
  return `${Math.floor(whole / 60)} min ${String(whole % 60).padStart(2, '0')} s`;
}
