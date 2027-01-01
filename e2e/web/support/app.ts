/**
 * The `test` every browser spec imports. Each test gets its own
 * `borrow-checker serve` on a private copy of the seeded template database,
 * and `baseURL` points at it, so no test sees another's writes. The server
 * reads the app from `web/build`.
 */
import { test as base } from '@playwright/test';
import { type ChildProcess, execFileSync, spawn } from 'node:child_process';
import { constants, copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export { expect } from '@playwright/test';

const E2E = join(import.meta.dirname, '..', '..');
const TARGET = join(E2E, '..', 'target');
const TEMPLATE_DB = join(E2E, 'fixtures', 'template.db');
const BIN = join(TARGET, 'debug', 'borrow-checker');

/** How long the server may take to listen; compiling the plugins on a busy CI runner is the slow case. */
const START_MS = 60_000;

/** One test's server and the files it runs on. */
export interface App {
  /** The origin serving the UI and `/rpc`, `http://127.0.0.1:<port>`. */
  url: string;
  /** The database the server has open. */
  dbPath: string;
  /** The documents root the server preopens for importers; empty at start. */
  docs: string;
  /**
   * Runs `borrow-checker <args>` on this test's database and returns stdout.
   * A failing call throws with the CLI's stderr in the message.
   */
  cli(...args: string[]): string;
}

// MARK: Server process

/** Servers still running, so a worker that exits early takes them with it. */
const running = new Set<ChildProcess>();
process.on('exit', () => {
  for (const server of running) server.kill('SIGKILL');
});

/** Kills `server` and resolves once it is gone. */
async function stop(server: ChildProcess): Promise<void> {
  if (server.exitCode !== null || server.signalCode !== null) return;
  const exited = new Promise((resolve) => server.once('exit', resolve));
  server.kill('SIGKILL');
  await exited;
}

/**
 * Resolves with the server's origin once it logs the address it bound.
 * Rejects with its log if it exits first or never listens.
 */
function listening(server: ChildProcess, log: () => string): Promise<string> {
  return new Promise((resolve, reject) => {
    const fail = (why: string) => {
      clearTimeout(timer);
      reject(new Error(`borrow-checker serve ${why}\n${log()}`));
    };
    const timer = setTimeout(() => fail(`did not listen within ${START_MS} ms`), START_MS);
    server.once('error', (err) => fail(`did not start: ${err.message}; run \`mise run //e2e:web:prepare\``));
    // `close` follows the last of stderr, which `exit` may precede.
    server.once('close', (code, signal) => fail(`exited with ${signal ?? `status ${code}`} before listening`));
    server.stderr!.on('data', () => {
      const addr = /\bserving addr=(\S+)\s/.exec(log())?.[1];
      if (addr === undefined) return;
      clearTimeout(timer);
      resolve(`http://${addr}`);
    });
  });
}

// MARK: Fixtures

export const test = base.extend<{ plugins: boolean; app: App }>({
  /**
   * Whether the server loads the built plugins. Compiling them adds seconds
   * to every start, so only specs that import turn it on.
   */
  plugins: [false, { option: true }],

  app: [
    async ({ plugins }, use, testInfo) => {
      mkdirSync(testInfo.outputDir, { recursive: true });
      const dir = mkdtempSync(join(testInfo.outputDir, 'app-'));
      const dbPath = join(dir, 'ledger.db');
      const docs = join(dir, 'docs');
      const noPlugins = join(dir, 'no-plugins');
      mkdirSync(docs);
      mkdirSync(noPlugins);
      copyFileSync(TEMPLATE_DB, dbPath, constants.COPYFILE_FICLONE);

      // Built from nothing: a developer's own `BC_*` settings, config file or
      // installed plugins would otherwise reach the server.
      const env: Record<string, string> = {
        PATH: process.env['PATH'] ?? '',
        ...(process.env['TZ'] === undefined ? {} : { TZ: process.env['TZ'] }),
        HOME: dir,
        XDG_CONFIG_HOME: join(dir, 'config'),
        XDG_DATA_HOME: join(dir, 'data'),
        BC_DB__PATH: dbPath,
        BC_BACKUP__DIR: join(dir, 'backups'),
        BC_IMPORT__DOCUMENTS_ROOT: docs,
        BORROW_CHECKER_PLUGIN_DIR: plugins ? join(TARGET, 'plugins') : noPlugins,
        RUST_LOG: 'info',
        NO_COLOR: '1',
      };

      let log = '';
      const server = spawn(BIN, ['serve', '--bind', '127.0.0.1:0'], {
        cwd: dir,
        env,
        stdio: ['ignore', 'ignore', 'pipe'],
      });
      running.add(server);
      server.once('exit', () => running.delete(server));
      server.stderr.setEncoding('utf8').on('data', (chunk: string) => { log += chunk; });

      try {
        const url = await listening(server, () => log);
        await use({
          url,
          dbPath,
          docs,
          cli(...args) {
            try {
              return execFileSync(BIN, args, { cwd: dir, env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
            } catch (err) {
              const stderr = (err as { stderr?: string }).stderr?.trim() ?? '';
              throw new Error(`borrow-checker ${args.join(' ')} failed: ${stderr || String(err)}`, { cause: err });
            }
          },
        });
      } finally {
        await stop(server);
      }

      if (testInfo.status === testInfo.expectedStatus) {
        rmSync(dir, { recursive: true, force: true });
      } else {
        const path = join(dir, 'server.log');
        writeFileSync(path, log);
        await testInfo.attach('server log', { path, contentType: 'text/plain' });
      }
    },
    // Its own budget, so a slow start is not charged to the test.
    { timeout: START_MS + 10_000 },
  ],

  /**
   * Serves an empty Google Fonts stylesheet, so pages use the fallback fonts. A
   * stalled font would hold off `load`, `networkidle` and `document.fonts.ready`
   * past the test timeout.
   */
  context: async ({ context }, use) => {
    await context.route('https://fonts.googleapis.com/**', (route) =>
      route.fulfill({ contentType: 'text/css', body: '' }),
    );
    await use(context);
  },

  baseURL: async ({ app }, use) => {
    await use(app.url);
  },
});
