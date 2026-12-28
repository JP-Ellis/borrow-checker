import type { AccountNode, Amount } from '#lib/api/generated/contract.ts';

/** The balance a sidebar row shows. */
export interface RowFigure {
  /** `null` when nothing is posted. Postings that net to zero give a zero. */
  amount: Amount | null;
  /** How many more commodities the roll-up holds. */
  extra: number;
  /** Whether `amount` includes money in archived sub-accounts. */
  archived: boolean;
}

/** The subtree's roll-up, or the account's own balance. */
export function rowFigure(
  {
    balance,
    has_postings,
    rollup,
    rollup_archived,
  }: Pick<AccountNode, 'balance' | 'has_postings' | 'rollup' | 'rollup_archived'>,
  includeDescendants: boolean,
): RowFigure {
  if (includeDescendants) {
    const amount = rollup[0] ?? null;
    return {
      amount,
      extra: Math.max(rollup.length - 1, 0),
      archived: amount !== null && rollup_archived.includes(amount.currency_code),
    };
  }
  return { amount: has_postings ? balance : null, extra: 0, archived: false };
}
