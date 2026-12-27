import { expect, test } from 'vitest';
import type {
  DecimalString,
  MetaEntryDto,
  MetaKeyDefDto,
  MetaTypeDto,
  MetaValueDto,
} from '#lib/api/generated/contract.ts';
import { metaKey } from '#lib/testing/definitions.ts';
import { type MetaDraft, seedMeta } from '#lib/wasm.ts';
import {
  classify,
  emitRows,
  firstText,
  insertBlank,
  isEmpty,
  type MetaRow,
  moveRow,
  rowsFromEntries,
  settled,
} from './meta-rows.ts';

const ACCOUNT = 'account_00000000000000000000000000';

function entry(key: string, value: MetaValueDto, mismatched = false): MetaEntryDto {
  return { key, value, mismatched };
}
const text = (key: string, value: string) => entry(key, { text: value });
const flagged = (key: string, value: string) => entry(key, { text: value }, true);

const PAYEE = text('payee', 'Generic Grocer');
const NOTE = text('note', 'first');
const NOTE_2 = text('note', 'second');
const GONE = text('offset', 'Assets:Bank:Savings');

/** One entry of each type. */
const SEVEN = [
  PAYEE,
  entry('invoice', { number: '1502.50' as DecimalString }),
  entry('reimbursed', { boolean: true }),
  entry('cleared', { date: '2026-05-02' }),
  entry('seen-at', { timestamp: '2023-11-14T22:13:20Z' }),
  entry('budgeted', { amount: { value: '42.00' as DecimalString, currency_code: 'AUD' } }),
  entry('offset', { account: ACCOUNT }),
];

const KEYS: MetaKeyDefDto[] = [
  metaKey('payee', 'text'),
  metaKey('invoice', 'number'),
  metaKey('reimbursed', 'boolean'),
  metaKey('cleared', 'date'),
  metaKey('seen-at', 'timestamp'),
  metaKey('budgeted', 'amount'),
  metaKey('offset', 'account'),
];

/** `source` with its controls changed by `change`. */
function edited(source: MetaEntryDto, change: Partial<MetaDraft>): MetaRow {
  return { uid: 0, source, draft: { ...seedMeta(source, KEYS, 'AUD'), ...change } };
}

/** A row the user added. */
function added(key: string, value: string, ty: MetaTypeDto = 'text'): MetaRow {
  return { uid: 0, source: null, draft: { ...seedMeta(null, [], 'AUD'), key, ty, text: value } };
}

const untouched = [...SEVEN, flagged('cleared', 'not-a-date'), text('shipment', 'in transit')];

test.each<[name: string, rows: MetaRow[], saved: MetaEntryDto[]]>([
  ['untouched rows save what they loaded with', rowsFromEntries(untouched), untouched],
  ['repeated keys keep their order', rowsFromEntries([NOTE, PAYEE, NOTE_2]), [NOTE, PAYEE, NOTE_2]],
  ['a row of each type saves its own type', SEVEN.map((e) => edited(e, {})), SEVEN],
  ['a blank row is left out', insertBlank(rowsFromEntries([PAYEE]), 'AUD').rows, [PAYEE]],
  [
    'a key the server would refuse is left out',
    [added('due date', 'tuesday'), added('1nvoice', '7'), added('payee', 'Generic Grocer')],
    [PAYEE],
  ],
  ['a value with no key is left out', [added('  ', 'orphaned')], []],
  ['a key is saved as the server stores it', [added('  Payee  ', 'Generic Grocer')], [PAYEE]],
  [
    'an account picked for a deleted one replaces its path',
    [edited(GONE, { account_id: ACCOUNT })],
    [entry('offset', { account: ACCOUNT })],
  ],
  [
    'a flagged value that still does not fit is saved as text',
    [edited(flagged('cleared', 'not-a-date'), { text: 'still not a date' })],
    [text('cleared', 'still not a date')],
  ],
  [
    'a repaired date is saved as text',
    [edited(flagged('cleared', 'not-a-date'), { text: '2026-05-02' })],
    [text('cleared', '2026-05-02')],
  ],
  [
    'a repaired amount is only what was typed',
    [edited(flagged('budgeted', 'about forty bucks'), { text: '42.00 USD' })],
    [text('budgeted', '42.00 USD')],
  ],
  [
    'a repaired boolean is only what was typed',
    [edited(flagged('reimbursed', 'yes'), { text: 'true' })],
    [text('reimbursed', 'true')],
  ],
  [
    'a flagged row that was cleared is left out',
    [edited(flagged('reimbursed', 'yes'), { text: '' })],
    [],
  ],
])('%s', (_, rows, saved) => {
  expect(emitRows(rows)).toEqual(saved);
});

test.each<[name: string, row: MetaRow, kind: string]>([
  ...SEVEN.map((e, i): [string, MetaRow, string] => [
    `a registered ${KEYS[i]?.ty}`,
    { uid: 0, source: e, draft: null },
    `typed ${KEYS[i]?.ty}`,
  ]),
  ['an account key holding text', { uid: 0, source: GONE, draft: null }, 'tombstone'],
  ['a deleted account with another picked', edited(GONE, { account_id: ACCOUNT }), 'typed account'],
  [
    'a flagged account',
    { uid: 0, source: flagged('offset', 'Assets:Bank'), draft: null },
    'mismatched account',
  ],
  [
    'an unregistered key',
    { uid: 0, source: text('shipment', 'in transit'), draft: null },
    'untyped',
  ],
  ['a registered key in capitals', added('Invoice', '7'), 'typed number'],
  ['a new key', added('shipment', '7', 'number'), 'typed number'],
])('%s shows as its kind', (_, row, kind) => {
  expect(Object.values(classify(row, KEYS)).join(' ')).toBe(kind);
});

test.each([
  ['the last row up', 2, true, [0, 2, 1]],
  ['the first row down', 0, false, [1, 0, 2]],
  ['the first row up', 0, true, null],
  ['the last row down', 2, false, null],
  ['an absent row', 99, true, null],
])('moving %s', (_, uid, up, order) => {
  const moved = moveRow(rowsFromEntries([NOTE, PAYEE, NOTE_2]), uid, up);
  expect(moved?.map((row) => row.uid) ?? null).toEqual(order);
});

test.each([
  ['below a row', 0, [0, 2, 1]],
  ['at the end', undefined, [0, 1, 2]],
])('a blank row %s is empty and not yet in error', (_, below, order) => {
  const { rows, uid } = insertBlank(rowsFromEntries([PAYEE, NOTE]), 'AUD', below);
  expect(rows.map((row) => row.uid)).toEqual(order);
  expect(rows.filter(isEmpty).map((row) => row.uid)).toEqual([uid]);
  expect(rows.map((row) => settled(row)?.key_error ?? null)).toEqual([null, null, null]);
});

test.each<[string, MetaEntryDto[], string | undefined]>([
  [
    'the first text, flagged or not',
    [flagged('payee', 'Generic Grocer'), text('payee', 'Other Merchant')],
    'Generic Grocer',
  ],
  ['no text under the key', [entry('payee', { number: '7' as DecimalString }), NOTE], undefined],
])('a payee from %s', (_, entries, payee) => {
  expect(firstText(entries, 'payee')).toBe(payee);
});
