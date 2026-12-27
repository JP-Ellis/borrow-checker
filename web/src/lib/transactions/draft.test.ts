import { expect, test } from 'vitest';
import type {
  Cost,
  EditPosting,
  MetaEntryDto,
  Posting,
  Transaction,
} from '#lib/api/generated/contract.ts';
import { insertBlank, rowsFromEntries } from '#lib/components/meta-rows.ts';
import { amount } from '#lib/testing/accounts.ts';
import { COMMODITIES } from '#lib/testing/editing.ts';
import { leg, registerRow } from '#lib/testing/register.ts';
import { seedMeta, settleLegs } from '#lib/wasm.ts';
import {
  baseOf,
  blankLeg,
  carryUids,
  contentKey,
  type DraftLeg,
  draftKey,
  draftOf,
  ghostAmounts,
  onSavedLegs,
  readDraft,
  type TransactionDraft,
} from './draft.ts';

/** Every value type, an entry that needs repair, a repeated key and an unregistered one. */
const METADATA: MetaEntryDto[] = [
  { key: 'payee', value: { text: 'Generic Grocer' }, mismatched: false },
  { key: 'invoice', value: { number: amount('1502.50').value }, mismatched: false },
  { key: 'reimbursed', value: { boolean: true }, mismatched: false },
  { key: 'cleared', value: { date: '2026-05-02' }, mismatched: false },
  { key: 'seen-at', value: { timestamp: '2023-11-14T22:13:20Z' }, mismatched: false },
  { key: 'budgeted', value: { amount: amount('42.00') }, mismatched: false },
  { key: 'offset', value: { account: 'account_00000000000000000000000000' }, mismatched: false },
  { key: 'cleared', value: { text: 'not-a-date' }, mismatched: true },
  { key: 'shipment', value: { text: 'in transit' }, mismatched: false },
  { key: 'shipment', value: { text: 'delivered' }, mismatched: false },
];
const LOT: Cost = { basis: { per_unit: amount('105.00') }, date: '2026-01-15', label: 'lot-a' };

function transaction(postings: Posting[], fields: Partial<Transaction> = {}): Transaction {
  return registerRow({ id: 't', description: 'weekly shop', postings, ...fields }).transaction;
}

/** Something of everything, whose last leg takes what the others leave over. */
const FULL = transaction(
  [
    { ...leg('Cash', '4.00', 'USD'), price: { total: amount('6.37') }, metadata: METADATA },
    { ...leg('Shares', '2', 'ACME'), cost: LOT, tags: [{ id: 'x', path: 'tag-x' }] },
    // One end alone cannot be typed, and still loads.
    { ...leg('Rates', '1.500'), spread_from: '2026-01-01' },
    { ...leg('Bank', '0'), amount: { Derived: [amount('-217.87')] } },
  ],
  { metadata: METADATA, tags: [{ id: 'w', path: 'work' }] },
);
const PAIR = transaction([leg('Bank', '-84.20'), leg('Food', '84.20')]);

function read(draft: TransactionDraft) {
  return readDraft(draft, settleLegs(draft.legs, COMMODITIES).legs);
}

/** `PAIR` as a draft, with `change` to its first leg. */
function pair(change: Partial<DraftLeg>, fields: Partial<TransactionDraft> = {}): TransactionDraft {
  const draft = draftOf(PAIR);
  return {
    ...draft,
    legs: draft.legs.map((leg, i) => (i === 0 ? { ...leg, ...change } : leg)),
    ...fields,
  };
}

function posting(change: Partial<DraftLeg>): EditPosting | undefined {
  const result = read(pair(change));
  if ('problem' in result) throw new Error(result.problem);
  return result.content.postings[0];
}

// MARK: Saving

test('an untouched draft saves exactly what was stored', () => {
  const { id, ...stored } = baseOf(FULL);
  expect(id).toBe('t');
  expect(read(draftOf(FULL))).toEqual({ content: stored });
});

test('an edit to one leg leaves the others exactly as stored', () => {
  const draft = draftOf(FULL);
  const legs = draft.legs.map((leg, i) => (i === 3 ? { ...leg, amount: '-217.87 AUD' } : leg));
  const result = read({ ...draft, description: 'edited', legs });
  if ('problem' in result) throw new Error(result.problem);
  const { postings } = baseOf(FULL);
  expect(result.content.postings.slice(0, 3)).toEqual(postings.slice(0, 3));
  expect(result.content.postings[3]?.amount).toEqual(amount('-217.87'));
});

test.each<[string, Partial<DraftLeg>, Partial<EditPosting>]>([
  ['a bare number, in the currency of the leg', { amount: '-9' }, { amount: amount('-9') }],
  ['another currency', { amount: 'USD -9' }, { amount: amount('-9', 'USD') }],
  ['a price', { amount: 'US$4 @ A$1.50' }, { price: { per_unit: amount('1.50') } }],
  ['no amount', { amount: ' ' }, { amount: null }],
  [
    'a cost',
    { amount: '2 ACME', cost: { is_total: true, basis: 'A$210', date: '', label: '' } },
    { cost: { basis: { total: amount('210') }, date: null, label: null } },
  ],
  [
    'a spread',
    { spreadFrom: ' 2026-01-01', spreadUntil: '2026-01-31' },
    { spread_from: '2026-01-01', spread_until: '2026-01-31' },
  ],
  ['another account', { account: { id: 'z', name: 'Z' }, accountText: 'Z' }, { account_id: 'z' }],
])('a leg saves %s', (_, change, saved) => {
  expect(posting(change)).toMatchObject(saved);
});

test.each<[string, TransactionDraft, string]>([
  [
    'the date',
    pair({}, { date: '2026-02-30' }),
    'invalid date: "2026-02-30". Write it as YYYY-MM-DD.',
  ],
  ['an amount', pair({ amount: 'XYZ 9' }), 'Leg 1 (Bank): '],
  [
    'a cost',
    pair({ cost: { is_total: false, basis: '-5', date: '', label: '' } }),
    'Leg 1 (Bank): cost: ',
  ],
  [
    'an account typed over the chosen one',
    pair({ accountText: 'Savings' }),
    'Leg 1 (Bank): "Savings" was typed but not chosen. Choose an account from the list, ' +
      'or press Escape in the box to get the old one back.',
  ],
  [
    'an account box left blank',
    pair({ accountText: '' }),
    'Leg 1 (Bank): the account was cleared and no other chosen. ',
  ],
  [
    'an account typed into a new leg',
    pair({}, { legs: [...draftOf(PAIR).legs, { ...blankLeg(9, 'AUD'), accountText: 'Savings' }] }),
    'Leg 3: "Savings" was typed but not chosen. Choose an account from the list.',
  ],
  [
    'a new leg with no account',
    pair({}, { legs: [...draftOf(PAIR).legs, blankLeg(9, 'AUD')] }),
    'Leg 3: no account',
  ],
  ['half a spread', pair({ spreadFrom: '2026-01-01' }), 'Leg 1 (Bank): spread: it needs'],
  [
    'a spread that is no date',
    pair({ spreadFrom: '2026-01-01', spreadUntil: 'June' }),
    'Leg 1 (Bank): spread: "June" is not a date.',
  ],
  [
    "an account typed into a leg's field",
    pair({ metadata: rowsFromEntries(METADATA).map((row) => ({ ...row, typed: 'Savings' })) }),
    'Leg 1 (Bank): field "payee": "Savings" was typed but not chosen.',
  ],
  [
    'an account typed into a field',
    pair({}, { metadata: [{ ...insertBlank([], 'AUD').rows[0], typed: 'Savings' } as never] }),
    'field "": "Savings" was typed but not chosen.',
  ],
])('a save refuses %s and says where', (_, draft, problem) => {
  expect(read(draft)).toEqual({ problem: expect.stringContaining(problem) });
});

test('two blank legs are refused', () => {
  const draft = draftOf(PAIR);
  const legs = draft.legs.map((leg) => ({ ...leg, amount: '' }));
  expect(read({ ...draft, legs })).toEqual({ problem: 'more than one leg has a blank amount' });
});

// MARK: Comparing

const blankRow = insertBlank([], 'AUD').rows;
test.each<[string, TransactionDraft, boolean]>([
  ['nothing', pair({}), false],
  [
    'a cost with no basis',
    pair({ cost: { is_total: true, basis: '', date: 'x', label: '' } }),
    false,
  ],
  ['an empty field', pair({}, { metadata: blankRow }), false],
  [
    'a field with a value and no key',
    pair(
      {},
      {
        metadata: [{ uid: 0, source: null, draft: { ...seedMeta(null, [], 'AUD'), text: 'x' } }],
      },
    ),
    true,
  ],
  ['an account typed but not chosen', pair({ accountText: 'Save' }), true],
  ['an amount', pair({ amount: 'AUD -84.2' }), true],
  ['a new leg', pair({}, { legs: [...draftOf(PAIR).legs, blankLeg(9, 'AUD')] }), true],
  ['the status', pair({}, { reconciliation: 'Flagged' }), true],
])('a draft that adds or changes %s', (_, draft, dirty) => {
  expect(draftKey(draft) !== draftKey(draftOf(PAIR))).toBe(dirty);
});

test.each<[string, Transaction, boolean]>([
  ['the status', { ...FULL, reconciliation: 'Flagged' }, true],
  ['the path of a tag', { ...FULL, tags: [{ id: 'w', path: 'job' }] }, true],
  ['trailing zeros', { ...PAIR, postings: [leg('Bank', '-84.2'), leg('Food', '84.200')] }, true],
  ['an amount', { ...PAIR, postings: [leg('Bank', '-84.2'), leg('Food', '842')] }, false],
  ['the order of the legs', { ...PAIR, postings: PAIR.postings.toReversed() }, false],
  ['the description', { ...FULL, description: 'x' }, false],
])('a copy that differs in %s', (_, copy, same) => {
  const original = copy.postings.length === PAIR.postings.length ? PAIR : FULL;
  expect(contentKey(baseOf(copy)) === contentKey(baseOf(original))).toBe(same);
});

// MARK: Replacing

test('a replaced draft keeps the uid of each leg that it still has', () => {
  const added = { ...draftOf(PAIR), legs: [...draftOf(PAIR).legs, blankLeg(2, 'AUD')] };
  const stored = transaction([...PAIR.postings, leg('New', '0')]);
  const uids = (next: Transaction) => carryUids(added, draftOf(next)).legs.map(({ uid }) => uid);
  expect(uids(stored)).toEqual([0, 1, 2]);
  expect(uids(transaction(PAIR.postings.toReversed()))).toEqual([1, 0]);
  expect(uids(transaction([leg('Other', '1'), ...PAIR.postings]))).toEqual([3, 0, 1]);
});

test('a leg added by a save takes the id it was stored with, though the user typed on', () => {
  const submitted = pair({}, { legs: [...draftOf(PAIR).legs, blankLeg(5, 'AUD')] });
  const saved = transaction([...PAIR.postings, leg('New', '0')]);
  const typed = { ...submitted, legs: [...submitted.legs.slice(1), blankLeg(6, 'AUD')] };
  const kept = onSavedLegs(typed, submitted, saved);
  expect(kept.legs.map(({ source }) => source?.id)).toEqual(['Food 84.20', 'New 0', undefined]);
});

// MARK: Inferred amounts

test.each([
  ['the server figure while clean', false, 3, ['-217.87 AUD']],
  ['nothing for a leg with an amount', false, 0, []],
  ['what the legs leave over once changed', true, 3, ['-217.870 AUD']],
])('a blank leg stands for %s', (_, dirty, index, shown) => {
  const { legs } = draftOf(FULL);
  const { balance } = settleLegs(legs, COMMODITIES);
  const leg = legs[index];
  if (leg === undefined) throw new Error('no such leg');
  const amounts = ghostAmounts(leg, dirty, balance);
  expect(amounts.map(({ value, currency_code }) => `${value} ${currency_code}`)).toEqual(shown);
});
