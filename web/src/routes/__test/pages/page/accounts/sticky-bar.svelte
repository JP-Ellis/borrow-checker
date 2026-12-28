<script lang="ts">
import type { ComponentProps } from 'svelte';
import AccountBar from '#lib/accounts/AccountBar.svelte';
import type { AccountStats, Amount, DecimalString } from '#lib/api/generated/contract.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import Specimen from '../../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });

const aud = (value: string): Amount => ({ value: value as DecimalString, currency_code: 'AUD' });

const STATS: AccountStats = {
  inflow: aud('1200.00'),
  outflow: aud('435.00'),
  internal: aud('250.00'),
  net: aud('765.00'),
  opening_balance: aud('3453.42'),
  closing_balance: aud('4218.42'),
  tx_count: 12,
  real_opening: null,
  real_closing: null,
  first_activity: null,
  includes_archived: false,
};

const CASES: readonly [caption: string, stats: ComponentProps<typeof AccountBar>['stats']][] = [
  ['no filter', { value: STATS, error: undefined, busy: false }],
  [
    'filtered, beside the real balance',
    {
      value: { ...STATS, real_closing: aud('5120.00') },
      error: undefined,
      busy: false,
    },
  ],
  ['reloading', { value: STATS, error: undefined, busy: true }],
  ['no figures', { value: undefined, error: undefined, busy: false }],
];
</script>

<div class="showcase">
  {#each CASES as [caption, stats] (caption)}
    <Specimen {caption}>
      <AccountBar path="Assets :: Bank :: Smart Access" {stats} onadd={() => {}} />
    </Specimen>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
  container: accounts-main / inline-size;
}
</style>
