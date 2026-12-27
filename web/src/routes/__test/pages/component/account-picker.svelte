<script lang="ts">
import type { AccountRef } from '#lib/api/generated/contract.ts';
import AccountPicker from '#lib/components/AccountPicker.svelte';

const ACCOUNTS: readonly AccountRef[] = [
  { id: 'a1', name: 'Assets :: Checking' },
  { id: 'a2', name: 'Assets :: Savings' },
  { id: 'e1', name: 'Expenses :: Groceries' },
  { id: 'e2', name: 'Expenses :: Dining' },
  { id: 'i1', name: 'Income :: Salary' },
];

let account = $state.raw<AccountRef | null>(null);
let text = $state('');
</script>

<div class="showcase">
  <section>
    <h3>Account picker</h3>
    <AccountPicker
      accounts={ACCOUNTS}
      {account}
      bind:text
      onpick={(picked) => {
        account = picked;
      }}
    />
    <p>selected id: {account?.id}</p>
  </section>
</div>

<style lang="scss">
.showcase {
  max-width: 28rem;
  padding: 1rem;
  display: flex;
  flex-direction: column;
  gap: 2rem;
}
</style>
