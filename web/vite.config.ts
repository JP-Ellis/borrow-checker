import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import { playwright } from '@vitest/browser-playwright';
import { defineConfig } from 'vitest/config';

export default defineConfig(({ mode }) => ({
  plugins: [
    sveltekit({
      // The server answers a path without an extension with `index.html`.
      adapter: adapter({ fallback: 'index.html' }),
      // Without it, `<style lang="scss">` reaches the browser uncompiled.
      preprocess: vitePreprocess(),
    }),
  ],
  define: { __QA__: JSON.stringify(mode !== 'production') },
  css: {
    preprocessorOptions: { scss: { loadPaths: ['../crates/bc-ui/style'] } },
  },
  server: {
    strictPort: true,
    // The server compares `Origin` with `Host`, so the browser's `Host` must
    // reach it unchanged.
    proxy: Object.fromEntries(
      ['/rpc', '/uploads'].map((path) => [
        path,
        { target: 'http://127.0.0.1:7171', changeOrigin: false },
      ]),
    ),
  },
  test: {
    projects: [
      {
        extends: true,
        test: {
          name: 'unit',
          environment: 'node',
          // The component project's locale, so both format alike.
          env: { LC_ALL: 'en_US.UTF-8' },
          setupFiles: ['vitest.setup.ts'],
          include: ['src/**/*.test.ts'],
          exclude: ['src/**/*.svelte.test.ts'],
        },
      },
      {
        extends: true,
        test: {
          name: 'component',
          setupFiles: ['vitest.setup.browser.ts'],
          include: ['src/**/*.svelte.test.ts'],
          browser: {
            enabled: true,
            headless: true,
            screenshotFailures: false,
            provider: playwright({ contextOptions: { locale: 'en-US' } }),
            instances: [{ browser: 'chromium' }],
          },
        },
      },
    ],
  },
}));
