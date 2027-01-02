<script lang="ts">
import type { AccountRef } from '#lib/api/generated/contract.ts';
import AccountPicker from '#lib/components/AccountPicker.svelte';
import { accountPath } from './params.ts';

interface Props {
  /** The input's `id`. */
  id: string;
  /** The `id` of a message about the value. */
  describedby?: string | undefined;
  /** The path of the account in effect, which `accounts` may lack. */
  path: string | null;
  accounts: readonly AccountRef[];
  /** Receives the path of the account picked, or `null` when the box is left empty. */
  onchange: (path: string | null) => void;
}

/** Picks an account by its path. Text that picks none goes back on blur. */
const { id, describedby, path, accounts, onchange }: Props = $props();

const account = $derived(
  path === null
    ? null
    : (accounts.find((known) => accountPath(known) === path) ?? { id: '', name: path }),
);
/** What the user typed. A new account in effect drops it. */
let typed = $derived.by((): string | null => {
  void path;
  return null;
});

function leave() {
  const emptied = typed?.trim() === '';
  typed = null;
  if (emptied) onchange(null);
}
</script>

<div
  onfocusout={({ currentTarget, relatedTarget }) => {
    if (!currentTarget.contains(relatedTarget as Node | null)) leave();
  }}
>
  <AccountPicker
    {id}
    {describedby}
    {accounts}
    {account}
    bind:text={
      () => typed ?? account?.name ?? '',
      (text) => {
        typed = text;
      }
    }
    onclear={leave}
    onpick={(picked) => onchange(accountPath(picked))}
  />
</div>
