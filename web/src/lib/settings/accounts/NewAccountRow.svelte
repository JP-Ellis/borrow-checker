<script lang="ts">
import { ACCOUNT_TYPES } from '#lib/accounts/tree.ts';
import AssetDetails from './AssetDetails.svelte';
import type { AccountDrafts, NewAccount } from './account-drafts.svelte.ts';
import CommonCells from './CommonCells.svelte';
import { type AccountFields, missing } from './fields.ts';
import type { KnownTags } from './known-tags.ts';
import { newParents } from './tree-order.ts';

interface Props {
  row: NewAccount;
  drafts: AccountDrafts;
  tags: KnownTags;
}

/** An account that Save will create. */
const { row, drafts, tags }: Props = $props();

const { key, fields, error: failure } = $derived(row);
const needs = $derived(missing(fields));
const parents = $derived(newParents(drafts.accounts, fields.account_type, fields.parent_id));

function edited(changes: Partial<AccountFields>) {
  drafts.editNew(key, changes);
}

function setType(value: string) {
  edited({ account_type: ACCOUNT_TYPES.find((type) => type === value) ?? null });
}
</script>

<tr data-testid="account-draft" aria-label="new account">
  <td>
    <input
      aria-label="name"
      placeholder="name"
      value={fields.name}
      oninput={({ currentTarget }) => edited({ name: currentTarget.value })}
    >
    {#if needs !== null}
      <span class="needs">{needs}</span>
    {/if}
    {#if failure}
      <p class="error" role="alert">{failure.message}</p>
    {/if}
  </td>
  <td>
    <select
      aria-label="parent"
      value={fields.parent_id ?? ''}
      onchange={({ currentTarget }) => drafts.setParent(key, currentTarget.value || null)}
    >
      <option value="">(top level)</option>
      {#each parents as { id, path } (id)}
        <option value={id}>{path}</option>
      {/each}
    </select>
    {#if fields.parent_id === null}
      <select
        aria-label="type"
        value={fields.account_type ?? ''}
        onchange={({ currentTarget }) => setType(currentTarget.value)}
      >
        <option value="">(type)</option>
        {#each ACCOUNT_TYPES as type (type)}
          <option value={type}>{type.toLowerCase()}</option>
        {/each}
      </select>
    {/if}
  </td>
  <CommonCells {fields} money={drafts.money} {tags} onedit={edited} />
  <td></td>
  <td>
    {#if fields.account_type === 'Asset'}
      <AssetDetails {fields} stored={null} money={drafts.money} onedit={edited} />
    {/if}
  </td>
  <td class="state">new</td>
  <td></td>
</tr>

<style lang="scss">
@use 'accounts';

td {
  @include accounts.cell;

  &:first-child { @include accounts.unsaved; }
}

input,
select { @include accounts.field; }

input { width: 16ch; }
.needs { @include accounts.error; }
.error { @include accounts.notice; }
.state { color: var(--bc-accent); }
</style>
