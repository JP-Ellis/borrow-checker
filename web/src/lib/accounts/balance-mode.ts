/** What the register's balance column shows. */
import type { Amount, DecimalString, RegisterRow } from '#lib/api/generated/contract.ts';
import type { BalanceAxis } from '#lib/components/balance-geometry.ts';
import { compareDecimals } from '#lib/wasm.ts';

/**
 * `real` is the account's own balance after each row. `sum` adds up the rows
 * that match, from the oldest. `off` hides the column.
 */
export type BalanceMode = 'real' | 'sum' | 'off';

const NEXT: Record<BalanceMode, BalanceMode> = { real: 'sum', sum: 'off', off: 'real' };

/** The mode the button turns to. */
export function nextMode(mode: BalanceMode): BalanceMode {
  return NEXT[mode];
}

/** Reads a stored mode. Anything unknown is `real`. */
export function parseMode(text: string | null): BalanceMode {
  return text === 'sum' || text === 'off' ? text : 'real';
}

/** The button's text. `filtered` is whether the query narrows more than dates. */
export function modeLabel(mode: BalanceMode, filtered: boolean): string {
  return `balance: ${mode === 'sum' && filtered ? 'filtered sum' : mode}`;
}

/** The row's figure, or `null` when it is hidden or moved several commodities. */
export function balanceOf(row: RegisterRow, mode: BalanceMode): Amount | null {
  switch (mode) {
    case 'real':
      return row.balance_after;
    case 'sum':
      return row.filtered_sum_after;
    case 'off':
      return null;
  }
}

const ZERO = '0' as DecimalString;

/** The ends of each commodity's bar over `rows`, by currency code. */
export function balanceAxes(
  rows: readonly RegisterRow[],
  mode: BalanceMode,
): ReadonlyMap<string, BalanceAxis> {
  const axes = new Map<string, BalanceAxis>();
  for (const row of rows) {
    const amount = balanceOf(row, mode);
    if (amount === null) continue;
    const { value, currency_code } = amount;
    const [lo, hi] = axes.get(currency_code) ?? [ZERO, ZERO];
    axes.set(currency_code, [
      compareDecimals(value, lo) < 0 ? value : lo,
      compareDecimals(value, hi) > 0 ? value : hi,
    ]);
  }
  return axes;
}
