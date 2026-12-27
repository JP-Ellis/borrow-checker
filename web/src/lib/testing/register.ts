/** Register rows for tests and QA pages. */
import type {
  DecimalString,
  Posting,
  RegisterRow,
  Transaction,
} from '#lib/api/generated/contract.ts';

/** A leg on `account`, whose id is its path. */
export function leg(account: string, value: string, currency_code = 'AUD'): Posting {
  return {
    id: `${account} ${value}`,
    account: { id: account, name: account },
    amount: { Stored: { value: value as DecimalString, currency_code } },
    metadata: [],
    tags: [],
    spread_from: null,
    spread_until: null,
    price: null,
    cost: null,
  };
}

/** A row of a reconciled, balanced transaction, with `fields` over it. */
export function registerRow(
  transaction: Partial<Transaction> & { id: string },
  fields: Partial<Omit<RegisterRow, 'transaction'>> = {},
): RegisterRow {
  return {
    transaction: {
      date: '2026-04-30',
      description: '',
      metadata: [],
      reconciliation: 'Reconciled',
      tags: [],
      postings: [],
      audit: [],
      balanced: true,
      reverses: null,
      ...transaction,
    },
    matched_postings: [],
    headline: [],
    headline_price: null,
    balance_after: null,
    filtered_sum_after: null,
    ...fields,
  };
}

/** The metadata of a transaction paid to `text`. */
export function payee(text: string): Transaction['metadata'] {
  return [{ key: 'payee', value: { text }, mismatched: false }];
}
