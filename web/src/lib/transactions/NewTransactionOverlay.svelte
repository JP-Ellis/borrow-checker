<script lang="ts">
import { on } from 'svelte/events';
import { type AccountRef, call } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { useTransactionLink } from '#lib/stores/transaction-link.ts';
import type { Saved } from './editor.svelte.ts';
import NewTransactionDialog from './NewTransactionDialog.svelte';
import { warningsText } from './save-text.ts';

interface Props {
  /** The account of the first leg, if any. */
  account: AccountRef | null;
  onclose: () => void;
}

/** The dialog over the ledger's accounts. A toast says what became of the save. */
const { account, onclose }: Props = $props();

const toasts = useToasts();
const link = useTransactionLink();

const accounts = resource(
  () => 'list_accounts' as const,
  async (command) => (await call(command)).value,
);
// The user may have made the account they need in another window.
$effect(() => on(window, 'focus', () => accounts.refetch()));

function onsaved(saved: Saved) {
  onclose();
  if (saved.warnings.length === 0) toasts.push('success', 'Transaction saved');
  else toasts.pushSticky('warn', warningsText(saved.warnings), link.view(saved));
}
</script>

<NewTransactionDialog {account} {accounts} {onsaved} {onclose} />
