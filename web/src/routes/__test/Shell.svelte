<script lang="ts">
import type { Snippet } from 'svelte';
import { page } from '$app/state';

/** The frame of every QA page: a path back up, and a light/dark toggle. */
const { children }: { children: Snippet } = $props();

let dark = $state(false);

const crumbs = $derived(
  page.url.pathname
    .split('/')
    .filter((segment) => segment !== '')
    .map((segment, i, all) => ({ segment, path: `/${all.slice(0, i + 1).join('/')}` })),
);

function toggle() {
  dark = !dark;
  document.documentElement.setAttribute('data-theme', dark ? 'dark' : 'light');
}
</script>

<div class="shell" data-sveltekit-reset="false">
  <div class="topbar">
    <nav class="breadcrumbs" aria-label="QA navigation">
      {#each crumbs as { segment, path }, i (path)}
        {#if i > 0}
          <span class="sep">/</span>
        {/if}
        {#if i < crumbs.length - 1}
          <a href={path}>{segment}</a>
        {:else}
          <span class="current">{segment}</span>
        {/if}
      {/each}
    </nav>
    <button class="scheme" type="button" title="toggle light/dark" onclick={toggle}>
      {dark ? 'light' : 'dark'}
    </button>
  </div>

  <main>{@render children()}</main>
</div>

<style lang="scss">
.shell {
  display: flex;
  flex-direction: column;
  height: 100dvh;
}

.topbar {
  display: flex;
  align-items: center;
  gap: var(--bc-space-5);
  padding: 0 var(--bc-space-7);
  height: 40px;
  background: var(--bc-surface);
  border-bottom: 1px solid var(--bc-border);
  flex-shrink: 0;
}

.breadcrumbs {
  display: flex;
  align-items: center;
  gap: var(--bc-space-1);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-label);
  color: var(--bc-ink-mute);
  flex: 1;
  overflow: hidden;
  white-space: nowrap;

  a {
    color: var(--bc-ink-soft);
    text-decoration: none;

    &:hover { color: var(--bc-ink); }
  }
}

.sep { color: var(--bc-border-strong); }
.current { color: var(--bc-ink); }

.scheme {
  flex-shrink: 0;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  padding: 2px var(--bc-space-3);
  height: 24px;
  background: transparent;
  border: 1px solid var(--bc-border);
  color: var(--bc-ink-mute);
  cursor: pointer;
  border-radius: var(--bc-radius-tag);
  line-height: 1;

  &:hover {
    background: var(--bc-surface-alt);
    color: var(--bc-ink);
  }
}

main {
  flex: 1;
  overflow: auto;
  background: var(--bc-bg);
}
</style>
