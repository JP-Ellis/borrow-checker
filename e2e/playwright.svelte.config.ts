/**
 * The browser suite against the Svelte UI in `web/build`: the projects of
 * `playwright.config.ts`, limited to the specs in `svelte-specs.ts`.
 */
import { defineConfig } from '@playwright/test';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { SVELTE_QA, SVELTE_WEB } from './svelte-specs.js';
import type { Ui } from './web/support/app.js';

const DISCOVER = 'discover.spec.ts';

const missing = [...SVELTE_WEB.map((file) => join('web', file)), ...SVELTE_QA.map((file) => join('qa', file))]
  .filter((file) => !existsSync(join(import.meta.dirname, file)));
if (missing.length > 0) {
  throw new Error(`svelte-specs.ts lists files that do not exist: ${missing.join(', ')}`);
}

// `qa/routes.ts` reads it while Playwright collects, before any fixture exists.
process.env['QA_ROUTES_FILE'] = '.routes.svelte.json';

export default defineConfig<{ ui: Ui }>({
  workers: '100%',
  fullyParallel: true,
  use: { ui: 'svelte' },
  projects: [
    { name: 'web', testDir: './web', testMatch: [...SVELTE_WEB], outputDir: './test-results/svelte/web' },
    {
      name: 'qa-discover',
      testDir: './qa',
      testMatch: SVELTE_QA.filter((file) => file === DISCOVER),
      outputDir: './test-results/svelte/qa-discover',
    },
    {
      name: 'qa',
      testDir: './qa',
      testMatch: SVELTE_QA.filter((file) => file !== DISCOVER),
      outputDir: './test-results/svelte/qa',
    },
  ],
});
