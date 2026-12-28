/**
 * Browser suite against `borrow-checker-server`. `support/app.ts` starts one
 * server per test on a private copy of the seeded database, so every project
 * runs fully parallel; `web:prepare` seeds and builds first.
 *
 * `web` drives the app's flows. `qa` checks the `/__test` QA pages, whose
 * routes `qa-discover` crawls into `qa/.routes.json`; it runs as a separate
 * first invocation because Playwright collects every spec before any runs.
 */
import { defineConfig } from '@playwright/test';

export default defineConfig({
  workers: '100%',
  fullyParallel: true,
  // One directory per project: a run clears its own, and `test:web` runs three.
  projects: [
    // `bc-ui` has no Upload control.
    { name: 'web', testDir: './web', testIgnore: 'import-upload.spec.ts', outputDir: './test-results/web' },
    { name: 'qa-discover', testDir: './qa', testMatch: 'discover.spec.ts', outputDir: './test-results/qa-discover' },
    { name: 'qa', testDir: './qa', testIgnore: 'discover.spec.ts', outputDir: './test-results/qa' },
  ],
});
