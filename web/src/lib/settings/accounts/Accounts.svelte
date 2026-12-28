<script lang="ts">
import type { AccountDetail, ApiError } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import SkeletonBar from '#lib/components/SkeletonBar.svelte';
import type { Resource } from '#lib/resource.svelte.ts';
import SaveBar from '../SaveBar.svelte';
import AccountRow from './AccountRow.svelte';
import type { AccountDrafts } from './account-drafts.svelte.ts';
import type { KnownTags } from './known-tags.ts';
import NewAccountRow from './NewAccountRow.svelte';

interface Props {
  accounts: Pick<Resource<unknown, AccountDetail[]>, 'value' | 'error' | 'refetch'>;
  /** The staged edits of `accounts`. */
  drafts: AccountDrafts;
  tags: KnownTags & {
    /** Why the last load failed. */
    error: ApiError | undefined;
    refetch: () => void;
  };
  /** The account whose row a link asked for. */
  focus?: string | null;
  /** Whether a write has landed since `accounts` loaded. */
  outdated?: boolean;
}

/** Every account in tree order. Edits are staged until Save. */
const { accounts, drafts, tags, focus = null, outdated = false }: Props = $props();

const HEADINGS = [
  'Account',
  'Parent',
  'Description',
  'Tags',
  'Commodities',
  'Opened',
  'Closed',
  'Acquisition',
  'State',
];
const SKELETON_ROWS = [0, 1, 2, 3];

let open = $state<{ id: string; panel: 'close' | 'archive' } | null>(null);
const { rows, added, count } = $derived(drafts);
</script>

<SaveBar
  name="accounts"
  open={count > 0}
  label={count === 1 ? 'save 1 change' : `save ${count} changes`}
  saving={drafts.saving}
  onsave={() => drafts.save()}
  ondiscard={() => drafts.discard()}
/>

<div class="panel" data-testid="accounts-panel">
  <h1>Accounts</h1>
  <p class="intro">
    Every account in tree order, archived ones dimmed. Edits are staged until you save.
  </p>

  {#if tags.error}
    <p class="notice" role="alert" data-testid="accounts-tags-error">
      // tags failed to load — {tags.error.message}
      <button type="button" onclick={() => tags.refetch()}>retry</button>
    </p>
  {/if}
  {#if accounts.error && accounts.value !== undefined}
    <p class="notice" role="alert" data-testid="accounts-reload-error">
      // reload failed — {accounts.error.message}
      <button type="button" disabled={drafts.saving} onclick={() => accounts.refetch()}>
        retry
      </button>
    </p>
  {/if}

  {#if accounts.value === undefined && accounts.error}
    <ErrorBanner message={`Failed to load accounts: ${accounts.error.message}`} />
  {:else if accounts.value !== undefined && rows.length === 0 && added.length === 0}
    <p class="empty" data-testid="accounts-empty">// no accounts yet</p>
  {:else}
    <div class="scroll">
      <table data-testid={accounts.value && 'accounts-table'}>
        <thead>
          <tr>
            {#each HEADINGS as heading (heading)}
              <th>{heading}</th>
            {/each}
            <th aria-label="actions"></th>
          </tr>
        </thead>
        <tbody>
          {#if accounts.value === undefined}
            {#each SKELETON_ROWS as skeleton (skeleton)}
              <tr>
                {#each HEADINGS as heading (heading)}
                  <td><SkeletonBar width="5rem" /></td>
                {/each}
                <td></td>
              </tr>
            {/each}
          {:else}
            {#each rows as { depth, account } (account.id)}
              <AccountRow
                {account}
                {depth}
                {drafts}
                {tags}
                focused={account.id === focus}
                {outdated}
                panel={open?.id === account.id ? open.panel : null}
                onpanel={(panel) => (open = panel && { id: account.id, panel })}
              />
            {/each}
            {#each added as row (row.key)}
              <NewAccountRow {row} {drafts} {tags} />
            {/each}
          {/if}
        </tbody>
      </table>
    </div>
  {/if}

  {#if accounts.value !== undefined || !accounts.error}
    <button
      class="add"
      type="button"
      disabled={accounts.value === undefined || drafts.saving}
      onclick={() => drafts.add()}
    >
      + add account
    </button>
  {/if}
</div>

<style lang="scss">
@use 'accounts';
@use '../settings';

.panel {
  @include settings.panel;
  max-width: 960px;
}

h1 { @include settings.title; }
.intro { @include settings.intro; }

.notice {
  @include accounts.notice;
  margin-block-end: var(--bc-space-4);

  button { @include settings.button; }
}

.empty {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
  color: var(--bc-ink-dim);
}

/* Ten columns are wider than the panel. */
.scroll {
  overflow-x: auto;
  container-type: inline-size;
}

table {
  width: 100%;
  border-collapse: collapse;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
}

th {
  text-align: start;
  font-weight: 500;
  color: var(--bc-ink-dim);
  font-size: var(--bc-text-eyebrow);
  text-transform: uppercase;
  letter-spacing: 0.05em;
  padding: 0 var(--bc-space-2) var(--bc-space-2);
  border-bottom: 1px solid var(--bc-border);
}

td { padding: var(--bc-space-2); }
.add { @include settings.add-button; }
</style>
