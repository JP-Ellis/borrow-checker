/**
 * The browser suite against the Svelte UI in `web/build`: the projects of
 * `playwright.config.ts`, collecting every spec.
 */
import { defineConfig } from '@playwright/test';
import type { Ui } from './web/support/app.js';

// `qa/routes.ts` reads it while Playwright collects, before any fixture exists.
process.env['QA_ROUTES_FILE'] = '.routes.svelte.json';

export default defineConfig<{ ui: Ui }>({
  workers: '100%',
  fullyParallel: true,
  use: { ui: 'svelte' },
  projects: [
    { name: 'web', testDir: './web', outputDir: './test-results/svelte/web' },
    {
      name: 'qa-discover',
      testDir: './qa',
      testMatch: 'discover.spec.ts',
      outputDir: './test-results/svelte/qa-discover',
    },
    { name: 'qa', testDir: './qa', testIgnore: 'discover.spec.ts', outputDir: './test-results/svelte/qa' },
  ],
});
