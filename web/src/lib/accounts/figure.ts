import type { AccountNode, Amount } from '#lib/api/generated/contract.ts';

/** The balance a sidebar row shows. */
export interface RowFigure {
  /** `null` when nothing is posted. Postings that net to zero give a zero. */
  amount: Amount | null;
  /** How many more commodities the roll-up holds. */
  extra: number;
}

/** The subtree's roll-up, or the account's own balance. */
export function rowFigure(
  { balance, has_postings, rollup }: Pick<AccountNode, 'balance' | 'has_postings' | 'rollup'>,
  includeDescendants: boolean,
): RowFigure {
  if (includeDescendants) {
    return { amount: rollup[0] ?? null, extra: Math.max(rollup.length - 1, 0) };
  }
  return { amount: has_postings ? balance : null, extra: 0 };
}
