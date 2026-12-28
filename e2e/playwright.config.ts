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

/** Specs of what only the Svelte app has: an Upload control, a separate WASM module and route chunks. */
const SVELTE_ONLY = ['import-upload.spec.ts', 'load-failure.spec.ts', 'stale-chunk.spec.ts'];

export default defineConfig({
  workers: '100%',
  fullyParallel: true,
  // One directory per project: a run clears its own, and `test:web` runs three.
  projects: [
    { name: 'web', testDir: './web', testIgnore: SVELTE_ONLY, outputDir: './test-results/web' },
    { name: 'qa-discover', testDir: './qa', testMatch: 'discover.spec.ts', outputDir: './test-results/qa-discover' },
    { name: 'qa', testDir: './qa', testIgnore: 'discover.spec.ts', outputDir: './test-results/qa' },
  ],
});
