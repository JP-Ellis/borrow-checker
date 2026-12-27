import { error } from '@sveltejs/kit';
import type { Component, Snippet } from 'svelte';
import type { PageLoad } from './$types';

interface QaPage {
  Shell: Component<{ children: Snippet }>;
  Content: Component;
}

/**
 * Shows each file in `../pages` at its own path. One route covers them all,
 * because a production build drops the imports below but never a route's page.
 */
export const load: PageLoad<QaPage> = async ({ params }) => {
  if (__QA__) {
    const pages = import.meta.glob<{ default: Component }>('/src/routes/__test/pages/**/*.svelte');
    const path = `/src/routes/__test/pages/${params.page || 'index'}`;
    // SvelteKit warns about a file named `page.svelte` or `error.svelte`, so
    // those paths are an `index.svelte` in a directory.
    const page = pages[`${path}.svelte`] ?? pages[`${path}/index.svelte`];
    if (page !== undefined) {
      const [shell, content] = await Promise.all([import('../Shell.svelte'), page()]);
      return { Shell: shell.default, Content: content.default };
    }
  }
  error(404, 'Not Found');
};
