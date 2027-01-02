<script lang="ts">
import ArchiveAccount from '#lib/account-lifecycle/ArchiveAccount.svelte';
import CloseAccount from '#lib/account-lifecycle/CloseAccount.svelte';
import { lifecycleWrite } from '#lib/account-lifecycle/write.svelte.ts';
import { type AccountDetail, call } from '#lib/api/generated/contract.ts';
import DateField from '#lib/components/DateField.svelte';
import AssetDetails from './AssetDetails.svelte';
import type { AccountDrafts } from './account-drafts.svelte.ts';
import CommonCells from './CommonCells.svelte';
import { isDirty, rebased } from './edits.ts';
import { type AccountFields, fieldsOf } from './fields.ts';
import type { KnownTags } from './known-tags.ts';
import { parentChoices, stateOf } from './tree-order.ts';

type Panel = 'close' | 'archive';

interface Props {
  account: AccountDetail;
  depth: number;
  drafts: AccountDrafts;
  tags: KnownTags;
  /** Whether a link asked for this row. */
  focused: boolean;
  /** Whether a write has landed since the accounts loaded. */
  outdated: boolean;
  /** The panel open under this row. The table keeps one open at a time. */
  panel: Panel | null;
  onpanel: (panel: Panel | null) => void;
}

/** One saved account, edited in place. */
const { account, depth, drafts, tags, focused, outdated, panel, onpanel }: Props = $props();

const write = lifecycleWrite();

const staged = $derived(drafts.editOf(account.id));
const edit = $derived(rebased(account, staged, drafts.money));
const { base } = $derived(edit);
const fields = $derived({ ...fieldsOf(base, drafts.money), ...edit.fields });
const dirty = $derived(isDirty(base, edit.fields, drafts.money));
const lifecycle = $derived(stateOf(base));
const parents = $derived(parentChoices(drafts.accounts, base, [base.parent_id, fields.parent_id]));
const ref = $derived({ id: base.id, name: base.path });

const locked = $derived(dirty || write.busy || drafts.saving || outdated);
const shown = $derived(dirty ? null : panel);

let name: HTMLInputElement;
$effect(() => {
  if (!focused) return;
  name.scrollIntoView({ block: 'center' });
  name.focus({ preventScroll: true });
});

function edited(changes: Partial<AccountFields>) {
  drafts.edit(account, changes);
}

function toggle(wanted: Panel) {
  write.clear();
  onpanel(panel === wanted ? null : wanted);
}

function restore(action: 'reopen' | 'unarchive') {
  onpanel(null);
  void write.run(`${action} ${base.path}`, () => call(`${action}_account`, { id: base.id }));
}
</script>

{#snippet action(done: boolean, undo: 'reopen' | 'unarchive', wanted: Panel)}
  {#if done}
    <button type="button" disabled={locked} onclick={() => restore(undo)}>{undo}</button>
  {:else}
    <button
      type="button"
      disabled={locked}
      aria-expanded={shown === wanted}
      onclick={() => toggle(wanted)}
    >
      {wanted}…
    </button>
  {/if}
{/snippet}

<tr
  class={{ archived: base.archived, focused, dirty }}
  data-testid="account-row"
  data-account-id={base.id}
  aria-label={base.name}
  aria-current={focused ? 'true' : undefined}
>
  <td title={base.path}>
    <div style:padding-inline-start={`calc(${depth} * var(--bc-space-5))`}>
      <input
        bind:this={name}
        aria-label="name"
        value={fields.name}
        oninput={({ currentTarget }) => edited({ name: currentTarget.value })}
      >
      {#if dirty && edit.error}
        <p class="error" role="alert">
          {edit.error.message}
          {#if edit.error.conflict}
            <button type="button" disabled={drafts.saving} onclick={() => drafts.reload(account)}>
              reload
            </button>
          {/if}
        </p>
      {:else if shown === null && write.error !== undefined}
        <p class="error" role="alert">{write.error}</p>
      {/if}
    </div>
  </td>
  <td>
    <select
      aria-label="parent"
      value={fields.parent_id ?? ''}
      onchange={({ currentTarget }) => edited({ parent_id: currentTarget.value || null })}
    >
      <option value="">(top level)</option>
      {#each parents as { id, path } (id)}
        <option value={id}>{path}</option>
      {/each}
    </select>
  </td>
  <CommonCells {fields} money={drafts.money} {tags} onedit={edited} />
  <td>
    {#if base.closed_on !== null}
      <DateField
        label="closed"
        value={fields.closed_on}
        onchange={(closed_on) => {
          // Only `reopen` clears it.
          if (closed_on !== null) edited({ closed_on });
        }}
      />
    {/if}
  </td>
  <td>
    {#if base.account_type === 'Asset'}
      <AssetDetails
        {fields}
        stored={base.acquisition?.cost ?? null}
        money={drafts.money}
        onedit={edited}
      />
    {/if}
  </td>
  <td class={lifecycle}>{lifecycle}</td>
  <td class="actions">
    {@render action(base.closed_on !== null, 'reopen', 'close')}
    {@render action(base.archived, 'unarchive', 'archive')}
  </td>
</tr>
{#if shown !== null}
  <tr>
    <td class="panel" colspan="10">
      <div>
        {#if shown === 'close'}
          <CloseAccount account={ref} {write} ondone={() => onpanel(null)} />
        {:else}
          <ArchiveAccount account={ref} {write} ondone={() => onpanel(null)} />
        {/if}
      </div>
    </td>
  </tr>
{/if}

<style lang="scss">
@use 'accounts';
@use '../settings';

td { @include accounts.cell; }
/* On the row itself, since a child component draws some of its cells. */
tr.archived { opacity: 0.5; }
tr.focused { background: var(--bc-accent-soft); }
.dirty td:first-child { @include accounts.unsaved; }

input,
select { @include accounts.field; }

input { width: 16ch; }

button { @include settings.button; }

.actions button + button { margin-inline-start: var(--bc-space-1); }

td.active { color: var(--bc-good); }
td.closed { color: var(--bc-ink-mute); }
td.archived { color: var(--bc-ink-dim); }

.error { @include accounts.notice; }
.panel {
  padding: 0 0 var(--bc-space-2);

  /* The button that opens it is at the far end of a table that scrolls. */
  div {
    position: sticky;
    left: 0;
    width: 100cqi;
  }
}
</style>
