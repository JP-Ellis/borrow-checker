<script lang="ts">
import type { DecimalString } from '#lib/api/generated/contract.ts';
import Num from '#lib/components/Num.svelte';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';

// Every code below takes the fallback metadata.
provideCurrencies({ list: [], refresh: () => {} });

type Row = readonly [label: string, value: string, code: string];

const SECTIONS: readonly { title: string; subtitle: string; rows: readonly Row[] }[] = [
  {
    title: 'USD $',
    subtitle: '2 decimals · Western grouping',
    rows: [
      ['positive', '1284.56', 'USD'],
      ['zero', '0.00', 'USD'],
      ['negative', '-1284.56', 'USD'],
      ['one cent', '0.01', 'USD'],
      ['minus one cent', '-0.01', 'USD'],
      ['large', '1000000.00', 'USD'],
      ['large negative', '-1000000.00', 'USD'],
    ],
  },
  {
    title: 'AUD A$ · EUR € · GBP £',
    subtitle: '2 decimals · Western grouping · different symbols',
    rows: [
      ['AUD positive', '9100.00', 'AUD'],
      ['AUD negative', '-6900.00', 'AUD'],
      ['EUR positive', '9100.00', 'EUR'],
      ['EUR negative', '-6900.00', 'EUR'],
      ['GBP positive', '9100.00', 'GBP'],
      ['GBP negative', '-6900.00', 'GBP'],
    ],
  },
  {
    title: 'JPY ¥ · KRW ₩',
    subtitle: '0 decimal places — no fractional part rendered',
    rows: [
      ['JPY positive', '9100', 'JPY'],
      ['JPY zero', '0', 'JPY'],
      ['JPY negative', '-9100', 'JPY'],
      ['JPY large', '1000000', 'JPY'],
      ['KRW positive', '910000', 'KRW'],
      ['KRW negative', '-910000', 'KRW'],
    ],
  },
  {
    title: 'INR ₹',
    subtitle: '2 decimals · South Asian grouping (1,23,456)',
    rows: [
      ['hundreds', '456.00', 'INR'],
      ['thousands', '1234.00', 'INR'],
      ['lakhs', '123456.00', 'INR'],
      ['crores', '12345678.00', 'INR'],
      ['negative', '-12345678.00', 'INR'],
    ],
  },
  {
    title: 'BTC ₿',
    subtitle: '8 decimal places — minor unit is satoshi (10⁻⁸ BTC)',
    rows: [
      ['one satoshi', '0.00000001', 'BTC'],
      ['one thousand sat', '0.00001000', 'BTC'],
      ['one bitcoin', '1.00000000', 'BTC'],
      ['mixed', '1.23456789', 'BTC'],
      ['negative', '-0.50000000', 'BTC'],
    ],
  },
  {
    title: 'ETH',
    subtitle: '9 decimal places · symbol after · minor unit is nanoether',
    rows: [
      ['one nanoether', '0.000000001', 'ETH'],
      ['one ETH', '1.000000000', 'ETH'],
      ['mixed', '1.234567891', 'ETH'],
      ['negative', '-0.500000000', 'ETH'],
    ],
  },
];

const PLAIN: readonly Row[] = [
  ['positive', '1284.56', 'USD'],
  ['zero', '0.00', 'USD'],
  ['negative', '-1284.56', 'USD'],
];
</script>

{#snippet section(title: string, subtitle: string, rows: readonly Row[], plain = false)}
  <section>
    <p><strong>{title}</strong> — {subtitle}</p>
    <table>
      <thead>
        <tr>
          <th>label</th>
          <th>rendered (right-aligned → decimal aligns)</th>
        </tr>
      </thead>
      <tbody>
        {#each rows as [label, value, code] (label)}
          <tr>
            <td>{label}</td>
            <td><Num money={{ value: value as DecimalString, currency_code: code }} {plain} /></td>
          </tr>
        {/each}
      </tbody>
    </table>
  </section>
{/snippet}

<div class="showcase">
  {#each SECTIONS as { title, subtitle, rows } (title)}
    {@render section(title, subtitle, rows)}
  {/each}
  {@render section('plain', "the text's colour and no plus", PLAIN, true)}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
  max-width: 640px;
}

p {
  font-size: 11px;
  color: var(--bc-ink-mute);
  margin: 0 0 2px;
}

table {
  border-collapse: collapse;
  font-family: var(--bc-font-mono);
  font-size: 12px;
  width: 100%;
}

th,
td {
  padding: 4px 16px 4px 0;
  text-align: left;
  color: var(--bc-ink-mute);
}

th:last-child,
td:last-child {
  padding-right: 0;
  text-align: right;
}
</style>
