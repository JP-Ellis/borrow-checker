import { expect, test } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { CommodityInfo, DecimalString } from '#lib/api/generated/contract.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import Harness from '#lib/testing/Harness.svelte';
import BalanceCell, { type Balance } from './BalanceCell.svelte';

const POINTS: CommodityInfo = {
  id: 'commodity_1',
  code: 'POINTS',
  symbol: '★',
  aliases: [],
  decimals: 0,
  is_iso: false,
  symbol_after: false,
};

async function cell(balance: Balance | null) {
  let list = $state.raw<readonly CommodityInfo[]>([]);
  const screen = await render(Harness, {
    provide: () =>
      provideCurrencies({
        get list() {
          return list;
        },
        refresh: () => {},
      }),
    component: BalanceCell,
    with: { balance },
  });
  return { cell: screen.getByTestId('balance-cell'), load: () => (list = [POINTS]) };
}

test('a balance is named, and takes its symbol once the currencies load', async () => {
  const { cell: balance, load } = await cell({
    amount: { value: '-1500' as DecimalString, currency_code: 'POINTS' },
    axis: ['-2000' as DecimalString, '0' as DecimalString],
  });
  await expect.element(balance).toHaveTextContent('\u2212POINTS1,500.00');

  load();
  await expect.element(balance).toHaveTextContent('\u2212★1,500');
  await expect.element(balance).toHaveAttribute('aria-label', 'balance \u2212★1,500 POINTS');
});

test('no balance shows a dash', async () => {
  const { cell: balance } = await cell(null);
  await expect.element(balance).toHaveTextContent('—');
});
