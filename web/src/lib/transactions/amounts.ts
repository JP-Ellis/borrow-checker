/** Several amounts as one text. */
import type { Amount, CommodityInfo, PostingAmount } from '#lib/api/generated/contract.ts';
import { displayMetaFor } from '#lib/display-meta.ts';
import { formatAmount } from '#lib/wasm.ts';

/** Each amount in its own commodity. Nothing is added up. */
export function amountsText(
  amounts: readonly Amount[],
  currencies: readonly CommodityInfo[],
): string {
  return amounts
    .map((money) =>
      formatAmount(money, displayMetaFor(money.currency_code, currencies), 'standard'),
    )
    .join(', ');
}

/**
 * What the server worked out for a leg with no amount of its own, one amount
 * per commodity. Empty for a leg that has one, and when it could not tell.
 */
export function derivedAmounts(amount: PostingAmount): readonly Amount[] {
  return amount !== 'Ambiguous' && 'Derived' in amount ? amount.Derived : [];
}

/** The amount a leg was stored with, or `null` when it was left blank. */
export function storedAmount(amount: PostingAmount): Amount | null {
  return amount !== 'Ambiguous' && 'Stored' in amount ? amount.Stored : null;
}
