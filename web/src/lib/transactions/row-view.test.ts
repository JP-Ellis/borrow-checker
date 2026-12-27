import { expect, test } from 'vitest';
import type { Posting, Transaction } from '#lib/api/generated/contract.ts';
import { leg, payee, registerRow } from '#lib/testing/register.ts';
import { dateText, rowView } from './row-view.ts';

const posting = (account: string) => leg(account, '1');

const transaction = (fields: Partial<Transaction>): Transaction =>
  registerRow({ id: 'tx-1', postings: [posting('checking'), posting('groceries')], ...fields })
    .transaction;

/** Whether a posting is on one of `accounts`. */
const on =
  (...accounts: string[]) =>
  ({ account }: Posting) =>
    accounts.includes(account.id);

const flagged = payee('Kiosk').map((entry) => ({ ...entry, mismatched: true }));

test.each([
  [
    'the payee',
    { metadata: payee('Corner Shop'), description: 'weekly' },
    'Corner Shop',
    false,
    'C',
  ],
  ['a payee that needs repair', { metadata: flagged }, 'Kiosk', false, 'K'],
  ['the description', { description: 'weekly shop' }, 'weekly shop', true, 'W'],
  ['a blank payee', { metadata: payee(''), description: 'weekly shop' }, 'weekly shop', true, 'W'],
  ['a payee that starts with digits', { metadata: payee('123 Foo') }, '123 Foo', false, 'F'],
  ['neither', {}, '—', false, '?'],
])('name: %s', (_, fields, name, unnamed, initial) => {
  expect(rowView(transaction(fields), on())).toMatchObject({ name, unnamed, initial });
});

const THREE = [posting('checking'), posting('groceries'), posting('dining')];

test.each([
  ['the lone counterpart', transaction({}), on('checking'), 'groceries', null],
  [
    'only accounts outside a rolled-up set',
    transaction({ postings: THREE }),
    on('groceries', 'dining'),
    'checking',
    3,
  ],
  [
    'postings chosen by id',
    transaction({}),
    ({ id }: Posting) => id === posting('groceries').id,
    'checking',
    null,
  ],
])('category: %s', (_, tx, isFocal, category, split) => {
  expect(rowView(tx, isFocal)).toMatchObject({ category, split });
});

test.each([
  ['no year in view', null, '2026-04-30'],
  ['its own year in view', '2026', '04-30'],
  ['another year in view', '2025', '2026-04-30'],
])('dateText: %s', (_, year, expected) => {
  expect(dateText('2026-04-30', year)).toBe(expected);
});
