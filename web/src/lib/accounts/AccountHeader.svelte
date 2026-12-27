<script lang="ts">
import ArchiveAccount from '#lib/account-lifecycle/ArchiveAccount.svelte';
import CloseAccount from '#lib/account-lifecycle/CloseAccount.svelte';
import { lifecycleWrite } from '#lib/account-lifecycle/write.svelte.ts';
import { focusAccountHref, newAccountHref } from '#lib/account-links.ts';
import { type AccountDetail, type AccountNode, call } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import TagToken from '#lib/components/TagToken.svelte';
import { goto } from '$app/navigation';
import { metaText } from './meta-text.ts';

interface Props {
  node: AccountNode;
  detail: {
    /** `undefined` while loading, and after a failure. */
    value: AccountDetail | undefined;
    failed: boolean;
    /** Whether a write has landed since `value` loaded. */
    outdated: boolean;
  };
}

/**
 * An account's name, details and actions. `node` has no archive flag, so all
 * but `edit` wait for `detail`. Mount one per account: an open panel belongs to
 * the account it opened for.
 */
const { node, detail }: Props = $props();

const write = lifecycleWrite();
/** The panel open under the header. */
let open = $state<'close' | 'archive'>();
// A second click would otherwise repeat a write that has landed.
const blocked = $derived(write.busy || detail.outdated);

function toggle(panel: 'close' | 'archive') {
  write.clear();
  open = open === panel ? undefined : panel;
}

function restore(action: 'reopen' | 'unarchive') {
  const command = () => call(`${action}_account`, { id: node.id });
  open = undefined;
  void write.run(`${action} ${node.name}`, command);
}
</script>

{#snippet lifecycle(done: boolean, undo: 'reopen' | 'unarchive', panel: 'close' | 'archive')}
  {#if done}
    <button type="button" class="action" disabled={blocked} onclick={() => restore(undo)}>
      {undo}
    </button>
  {:else}
    <button
      type="button"
      class="action"
      disabled={blocked}
      aria-expanded={open === panel}
      onclick={() => toggle(panel)}
    >
      {panel}…
    </button>
  {/if}
{/snippet}

<div class="title_row">
  <div class="name_group">
    <span class="name">{node.name}</span>
    {#if node.mask !== null}
      <span class="mask">···· {node.mask}</span>
    {/if}
  </div>
  <div class="actions">
    {#if detail.value && detail.value.closed_on === null && !detail.value.archived}
      <a class="action" href={newAccountHref(node.account_type, node.id)}>+ sub-account</a>
    {/if}
    <a class="action" href={focusAccountHref(node.id)}>edit</a>
    {#if detail.value}
      {@render lifecycle(detail.value.closed_on !== null, 'reopen', 'close')}
      {@render lifecycle(detail.value.archived, 'unarchive', 'archive')}
    {/if}
  </div>
</div>
<p class="meta" data-testid="dashboard-meta">
  <span
    >{#if detail.failed}
      // details unavailable
    {:else if detail.value}
      {metaText(detail.value)}
    {/if}</span
  >
  {#each node.tags as { id, path } (id)}
    <TagToken label={path} />
  {/each}
</p>
{#if open === 'close'}
  <CloseAccount account={node} {write} ondone={() => (open = undefined)} />
{:else if open === 'archive'}
  <!-- An archived account leaves the sidebar. Its row in Settings can undo it. -->
  <ArchiveAccount account={node} {write} ondone={() => void goto(focusAccountHref(node.id))} />
{:else if write.error !== undefined}
  <ErrorBanner message={write.error} />
{/if}

<style lang="scss">
@use 'mixins/focus';

.title_row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--bc-space-3);
  margin-bottom: var(--bc-space-2);
}

.name_group {
  display: flex;
  align-items: baseline;
  gap: var(--bc-space-3);
  flex-shrink: 0;
  min-width: 0;
}

.name {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-page-title);
  font-weight: 500;
  color: var(--bc-ink);
}

.mask {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink-dim);
}

.actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--bc-space-1);
  margin-left: auto;
  justify-content: flex-end;
}

.action {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  padding: var(--bc-space-1) var(--bc-space-3);
  border: 1px solid var(--bc-border-strong);
  border-radius: var(--bc-radius-control);
  background: var(--bc-surface-accent);
  color: var(--bc-ink-soft);
  text-decoration: none;
  cursor: pointer;

  &:focus-visible { @include focus.focus-ring(2px); }

  &:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
}

/* Reserves its line while the details load, so the balance never shifts. */
.meta {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--bc-space-2);
  min-height: 1lh;
  margin: 0 0 var(--bc-space-4);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-mute);
}
</style>
