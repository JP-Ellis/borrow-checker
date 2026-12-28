import { describe, expect, test } from 'vitest';
import type { AccountDetail, AcquisitionDto, Amount } from '#lib/api/generated/contract.ts';
import { amount, assetNode, detailOf } from '#lib/testing/accounts.ts';
import { commodity } from '#lib/testing/definitions.ts';
import {
  type AccountFields,
  BLANK_FIELDS,
  type Change,
  changeOf,
  createArgs,
  fieldsOf,
  missing,
  readCost,
  readRate,
} from './fields.ts';

const MONEY = { currencies: [commodity('AUD', 'A$'), commodity('USD', 'US$')], display: 'AUD' };
const decimal = (text: string) => amount(text).value;

const JOINT = { id: 't1', path: 'joint' };
const WORK = { id: 't2', path: 'work' };
const RECORD: AcquisitionDto = {
  date: '2024-03-01',
  cost: amount('12000'),
  depreciation_policy: { type: 'straight_line', annual_rate: decimal('0.20') },
};
const BANK = detailOf(assetNode('Bank'), {
  parent_id: 'assets',
  description: 'Everyday banking',
  commodity_codes: ['AUD', 'USD'],
  tags: [JOINT, WORK],
  opened_on: '2024-01-01',
});
const OLD = { ...BANK, closed_on: '2025-06-30' };
const CAR = { ...BANK, acquisition: RECORD };
const FOOD: AccountDetail = { ...BANK, account_type: 'Expense' };

const ready = (patch: object) => ({ state: 'ready', patch }) as Change;
const NONE: Change = { state: 'none' };
const REFUSED: Change = { state: 'refused' };

describe('an edit', () => {
  test.each<[string, AccountDetail, Partial<AccountFields>, Change]>([
    ['of nothing', CAR, {}, NONE],
    ['of the name', BANK, { name: ' Banking ' }, ready({ name: 'Banking' })],
    [
      'that only adds outer spaces',
      BANK,
      { name: ' Bank ', description: 'Everyday banking ' },
      NONE,
    ],
    ['that blanks the description', BANK, { description: '  ' }, ready({ description: null })],
    ['to the top level', BANK, { parent_id: null }, ready({ parent_id: null })],
    [
      'of the commodity order',
      BANK,
      { commodity_codes: ['USD', 'AUD'] },
      ready({ commodity_codes: ['USD', 'AUD'] }),
    ],
    ['of the tag order', BANK, { tags: [WORK, JOINT] }, NONE],
    ['that drops a tag', BANK, { tags: [WORK] }, ready({ tag_ids: ['t2'] })],
    ['that clears the opening date', BANK, { opened_on: null }, ready({ opened_on: null })],
    ['of the closing date', OLD, { closed_on: '2025-05-31' }, ready({ closed_on: '2025-05-31' })],
    ['that clears the closing date', OLD, { closed_on: null }, NONE],
    ['of a closing date on an open account', BANK, { closed_on: '2025-05-31' }, NONE],
    [
      'of the cost',
      CAR,
      { cost: '11,500' },
      ready({ acquisition: { ...RECORD, cost: amount('11500') } }),
    ],
    ['that writes the same cost another way', CAR, { cost: '12,000.00' }, NONE],
    [
      'of the currency of the cost',
      CAR,
      { cost: 'US$12,000' },
      ready({ acquisition: { ...RECORD, cost: amount('12000', 'USD') } }),
    ],
    [
      'of the default currency, which leaves the cost alone',
      CAR,
      { commodity_codes: ['USD'], rate: '0.20' },
      ready({ commodity_codes: ['USD'] }),
    ],
    ['that clears the cost', CAR, { cost: '' }, ready({ acquisition: { ...RECORD, cost: null } })],
    ['of a refused cost', CAR, { cost: '12,00', name: 'Ute' }, REFUSED],
    ['of a refused rate', CAR, { rate: 'a fifth' }, REFUSED],
    [
      'that drops the rate it refused',
      CAR,
      { rate: 'a fifth', policy: 'none' },
      ready({ acquisition: { ...RECORD, depreciation_policy: { type: 'none' } } }),
    ],
    ['that types a cost and clears it again', BANK, { cost: '' }, NONE],
    ['of a cost on no asset', FOOD, { cost: '5' }, NONE],
  ])('%s', (_, stored, edits, expected) => {
    expect(changeOf(stored, edits, MONEY)).toEqual(expected);
  });
});

describe('a cost', () => {
  test.each<[string, string[], Amount | null]>([
    ['  ', ['USD'], null],
    ['12,000', ['USD', 'AUD'], amount('12000', 'USD')],
    ['A$12.50', ['USD'], amount('12.50')],
    ['3 * 4', ['USD'], amount('12', 'USD')],
    ['12', [], amount('12')],
  ])('of “%s” in %o reads', (text, codes, expected) => {
    expect(readCost(text, codes, MONEY)).toEqual({ value: expected });
  });

  test.each<[string, string]>([
    ['1,50', 'amount needs a decimal point (e.g. 1.50)'],
    ['dear', "unknown currency 'dear'"],
  ])('of “%s” is refused', (text, error) => {
    expect(readCost(text, ['AUD'], MONEY)).toEqual({ error });
  });

  test('shows its currency', () => {
    expect(fieldsOf(CAR, MONEY).cost).toBe('A$12,000');
  });
});

test.each([
  [' 0.25 ', { value: '0.25' }],
  ['.25', { value: '0.25' }],
  ['', { error: 'enter an annual rate' }],
  ['25%', { error: '“25%” is not a number' }],
])('the rate “%s” reads as %o', (text, expected) => {
  expect(readRate(text)).toEqual(expected);
});

describe('a new account', () => {
  const BOAT: AccountFields = { ...BLANK_FIELDS, name: ' Boat ', account_type: 'Asset' };
  const ARGS = {
    name: 'Boat',
    parent_id: null,
    account_type: 'Asset',
    description: null,
    commodity_codes: [],
    tag_ids: [],
    opened_on: null,
    acquisition: null,
  };

  test.each<[string, Partial<AccountFields>, object | null]>([
    ['of a name and type', { description: ' ' }, ARGS],
    [
      'with every field',
      { tags: [WORK, JOINT], commodity_codes: ['USD'], cost: '9000' },
      {
        ...ARGS,
        tag_ids: ['t2', 't1'],
        commodity_codes: ['USD'],
        acquisition: { date: null, cost: amount('9000', 'USD'), depreciation_policy: null },
      },
    ],
    [
      'that stopped being an asset',
      { account_type: 'Expense', cost: 'dear' },
      { ...ARGS, account_type: 'Expense' },
    ],
    ['with a refused cost', { cost: 'dear' }, null],
    ['with no name', { name: ' ' }, null],
    ['with no type', { account_type: null }, null],
  ])('%s', (_, fields, expected) => {
    expect(createArgs({ ...BOAT, ...fields }, MONEY)).toEqual(expected);
  });

  test.each<[Partial<AccountFields>, string | null]>([
    [{ name: ' ', account_type: null }, 'name is required'],
    [{ account_type: null }, 'pick a parent or a type'],
    [{}, null],
  ])('of %o needs %s', (fields, expected) => {
    expect(missing({ ...BOAT, ...fields })).toBe(expected);
  });
});
