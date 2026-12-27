<script lang="ts">
import type { ComponentProps } from 'svelte';
import { ApiError } from '#lib/api/generated/contract.ts';
import { assetNode } from '#lib/testing/accounts.ts';
import { provideEditing } from '#lib/testing/editing.ts';
import NewTransactionDialog from '#lib/transactions/NewTransactionDialog.svelte';
import Specimen from '../../Specimen.svelte';

provideEditing();

const LOADED = {
  value: [
    assetNode('Assets', { balance: null }),
    assetNode('Cash', { parent_id: 'assets' }),
    assetNode('Empty', { parent_id: 'assets', balance: null }),
    assetNode('Expenses', { balance: null, account_type: 'Expense' }),
    assetNode('Food', { parent_id: 'expenses', account_type: 'Expense' }),
  ],
  error: undefined,
};
const CASH = { id: 'cash', name: 'Cash' };

interface Case {
  caption: string;
  account?: typeof CASH;
  accounts: ComponentProps<typeof NewTransactionDialog>['accounts'];
  /** The amount to type into the first leg before a press of Save. */
  save?: string;
}

const CASES: readonly Case[] = [
  { caption: 'blank, as the top bar opens it', accounts: LOADED },
  { caption: 'on Assets :: Cash', account: CASH, accounts: LOADED },
  {
    caption: 'refused: the second leg has no account',
    account: CASH,
    accounts: LOADED,
    save: '-12.50',
  },
  { caption: 'loading the accounts', accounts: { value: undefined, error: undefined } },
  {
    caption: 'the accounts did not load',
    accounts: {
      value: undefined,
      error: new ApiError({ kind: 'internal', detail: 'connection refused' }),
    },
  },
];

function submit(amount: string | undefined) {
  return (frame: HTMLElement) => {
    const box = frame.querySelector<HTMLInputElement>('[data-testid="posting-amount"]');
    if (amount === undefined || box === null) return;
    box.value = amount;
    box.dispatchEvent(new Event('input', { bubbles: true }));
    requestAnimationFrame(() =>
      frame.querySelector<HTMLButtonElement>('[aria-label="save transaction"]')?.click(),
    );
  };
}
</script>

<div class="showcase">
  {#each CASES as { caption, account = null, accounts, save } (caption)}
    <Specimen {caption}>
      <div class="frame" {@attach submit(save)}>
        <NewTransactionDialog {account} {accounts} onsaved={() => {}} onclose={() => {}} />
      </div>
    </Specimen>
  {/each}
</div>

<style lang="scss">
/* A transformed box contains the fixed overlay. */
.frame {
  position: relative;
  height: 720px;
  border: 1px solid var(--bc-border);
  transform: translateZ(0);
}

.showcase {
  display: flex;
  flex-direction: column;
  gap: 24px;
  padding: 24px;
}
</style>
