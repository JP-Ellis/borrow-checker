import type { TransferSuggestion } from '#lib/api/generated/contract.ts';
import { amount } from './accounts.ts';

/** A mortgage payment and its receipt, for tests and QA pages. */
export function suggestion(fields: Partial<TransferSuggestion> = {}): TransferSuggestion {
  return {
    debit: 'debit-1',
    credit: 'credit-1',
    amount: amount('500.00'),
    date_debit: '2026-07-05',
    date_credit: '2026-07-06',
    debit_account: 'Savings',
    credit_account: 'Mortgage',
    debit_narration: 'TFR TO MORTGAGE',
    credit_narration: 'TRANSFER RECEIVED',
    ...fields,
  };
}
