<script lang="ts">
import { on } from 'svelte/events';
import { focusAccountHref } from '#lib/account-links.ts';
import AccountView from '#lib/accounts/AccountView.svelte';
import { expandedAccounts, IncludeDescendants } from '#lib/accounts/preferences.svelte.ts';
import Sidebar from '#lib/accounts/Sidebar.svelte';
import { call } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import type { PageProps } from './$types';

const { params }: PageProps = $props();

const writes = useWriteEpoch();
const accounts = resource(
  () => ({ writes: writes.value }),
  async () => (await call('list_accounts')).value,
);
// Another window may have changed the ledger.
$effect(() => on(window, 'focus', () => accounts.refetch()));

const include = new IncludeDescendants();
const expanded = expandedAccounts(
  () => accounts.value,
  () => params.id,
);

/** A phone starts with the dots. */
let collapsed = $state(window.innerWidth <= 480);

const node = $derived(accounts.value?.find(({ id }) => id === params.id));

/** The account the URL names when the sidebar does not list it. */
const unlisted = resource(
  () =>
    accounts.value === undefined || node !== undefined || params.id === undefined
      ? undefined
      : { id: params.id, writes: writes.value },
  async ({ id }) => (await call('get_account_detail', { id })).value,
);
const archived = $derived(
  unlisted.value?.archived && unlisted.value.id === params.id ? unlisted.value : undefined,
);

let main = $state<HTMLElement>();

$effect(() => {
  document.title = node === undefined ? 'borrow-checker' : `${node.name} · borrow-checker`;
  return () => {
    document.title = 'borrow-checker';
  };
});
</script>

<div class="accounts">
  <div class={['sidebar', collapsed && 'sidebar_collapsed']}>
    <div class="sidebar_content">
      {#if accounts.error}
        <div class="notice">Error: {accounts.error.message}</div>
      {:else if accounts.value === undefined}
        <div class="notice">Loading accounts…</div>
      {:else}
        <Sidebar
          nodes={accounts.value}
          selectedId={params.id}
          {collapsed}
          {expanded}
          includeDescendants={include.on}
        />
      {/if}
    </div>
    <button
      type="button"
      class="sidebar_toggle"
      aria-label="toggle sidebar"
      onclick={() => (collapsed = !collapsed)}
    >
      {collapsed ? '›' : '‹'}
    </button>
  </div>

  <div class="main" data-testid="accounts-main-scroll" bind:this={main}>
    {#if archived}
      <div class="notice">
        // {archived.path} is archived ·
        <a href={focusAccountHref(archived.id)}>open in settings</a>
      </div>
    {:else if node === undefined}
      <div class="notice">// select an account from the sidebar</div>
    {:else if main}
      {#key node.id}
        <AccountView {node} nodes={accounts.value ?? []} {include} scroller={main} />
      {/key}
    {/if}
  </div>
</div>

<style lang="scss">
@use 'mixins/focus';
@use 'tokens/breakpoints' as bp;

.accounts {
  display: flex;
  height: 100%;
  overflow: hidden;
}

.sidebar {
  width: var(--bc-sidebar-width);
  flex-shrink: 0;
  border-right: 1px solid var(--bc-border);
  background: var(--bc-surface);
  position: relative;
  transition: width var(--bc-duration) var(--bc-ease-out);
}

/* Scrolls inside the sidebar, whose own scrollbar would appear because the
   toggle hangs over its edge. */
.sidebar_content {
  height: 100%;
  overflow-y: auto;
}

.sidebar_collapsed { width: var(--bc-sidebar-collapsed-width); }

.sidebar_toggle {
  position: absolute;
  top: var(--bc-space-7);
  right: calc(-1 * var(--bc-space-5));
  width: var(--bc-sidebar-toggle-size);
  height: var(--bc-sidebar-toggle-size);
  border-radius: 50%;
  background: var(--bc-surface-accent);
  border: 1px solid var(--bc-border-strong);
  display: flex;
  align-items: center;
  justify-content: center;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-accent);
  cursor: pointer;
  /* Hangs over the main column, so it must clear the account bar's layer. */
  z-index: var(--bc-z-overlay);

  &:focus-visible { @include focus.focus-ring(2px); }
}

.main {
  flex: 1;
  overflow-y: auto;
  position: relative;
  background: var(--bc-bg);
  container: accounts-main / inline-size;
}

/* The dots replace the tree, whatever the toggle says. */
@media (max-width: #{bp.$bp-md - 1px}) {
  .sidebar { width: var(--bc-sidebar-collapsed-width); }
  .sidebar_toggle { display: none; }
}

.notice a { color: var(--bc-accent); }

.notice {
  padding: var(--bc-space-9);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink-dim);
}
</style>
