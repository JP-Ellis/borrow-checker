/** That values cross the `bc-wasm` boundary intact. Its rules have Rust tables. */
import { expect, test } from 'vitest';
import type {
  AccountType,
  Amount,
  BudgetIntent,
  Cost,
  DecimalString,
  MetaEntryDto,
  Period,
  QueryCatalog,
} from '#lib/api/generated/contract.ts';
import { commodity, metaKey } from '#lib/testing/definitions.ts';
import {
  acceptSuggestion,
  analysePalette,
  CatalogHandle,
  type ChartScale,
  type CostDraft,
  chartScale,
  chartShares,
  costDraft,
  costText,
  type DisplayMeta,
  defaultIntentFor,
  defaultSpread,
  type EnterOutcome,
  enterPalette,
  firstConflict,
  formatAmount,
  type LegDraft,
  legText,
  liftCostBlock,
  metaText,
  type Notation,
  type PaletteInput,
  percentText,
  periodDraft,
  periodWindow,
  previewTarget,
  quoteText,
  readPeriod,
  type SettledLeg,
  seedMeta,
  settleLegs,
  settleMeta,
  spreadLabel,
  switchPeriod,
} from '#lib/wasm.ts';

const AUD: DisplayMeta = {
  code: 'AUD',
  symbol: 'A$',
  decimals: 2,
  is_iso: true,
  symbol_after: false,
};
const POINTS: DisplayMeta = { ...AUD, code: 'POINTS', symbol: '★', decimals: 0, is_iso: false };
const GRAMS: DisplayMeta = {
  code: 'GOLD',
  symbol: 'g',
  decimals: 3,
  is_iso: false,
  symbol_after: true,
};

test.each<[string, string, DisplayMeta, Notation, string]>([
  ['an ISO currency', '1234.5', AUD, 'standard', '+A$1,234.50'],
  ['a negative', '-1234.5', AUD, 'standard', '\u2212A$1,234.50'],
  ['a magnitude', '1234.5', AUD, 'magnitude', 'A$1,234.50'],
  ['a compact figure', '43210', AUD, 'compact', '+A$43.2K'],
  ['a non-ISO commodity', '1500', POINTS, 'standard', '+★1,500'],
  ['a symbol after the amount', '1.5', GRAMS, 'standard', '+1.500\u00a0g'],
  ['zero after rounding', '-0.004', AUD, 'standard', 'A$0.00'],
  [
    'more digits than a float holds',
    '12345678901234567.89',
    AUD,
    'standard',
    '+A$12,345,678,901,234,567.89',
  ],
])('formatAmount writes %s', (_, value, meta, notation, expected) => {
  const amount = { value: value as DecimalString, currency_code: meta.code };
  expect(formatAmount(amount, meta, notation)).toBe(expected);
});

test.each<[string, Period, string, string]>([
  [
    'a financial year',
    { type: 'financial_year', start_month: 7, start_day: 1 },
    '2025-07-01',
    '2026-07-01',
  ],
  ['a fortnight', { type: 'fortnightly', anchor: '2026-03-02' }, '2026-03-16', '2026-03-30'],
])('periodWindow bounds %s', (_, period, start, until) => {
  expect(periodWindow(period, '2026-03-20')).toEqual({ start, until });
});

const CURRENCIES = [commodity('AUD', 'A$'), commodity('AAPL', null)];

const amount = (value: string, currency_code = 'AUD'): Amount => ({
  value: value as DecimalString,
  currency_code,
});
const leg = (text: string, cost: CostDraft | null = null): LegDraft => ({
  amount: text,
  currency: 'AUD',
  cost,
});

const LOT: Cost = { basis: { per_unit: amount('105.00') }, date: '2024-03-01', label: 'lot-a' };
const LOT_DRAFT: CostDraft = {
  is_total: false,
  basis: 'AUD 105.00',
  date: '2024-03-01',
  label: 'lot-a',
};

test('settleLegs reads a split with a price, a cost and an elided leg', () => {
  const legs = [leg('AAPL -20 @ A$1,150.00', LOT_DRAFT), leg('23,000.00'), leg('')];
  expect(settleLegs(legs, CURRENCIES)).toEqual({
    legs: [
      {
        state: 'stated',
        amount: amount('-20', 'AAPL'),
        price: { per_unit: amount('1150.00') },
        cost: LOT,
        weight: amount('-2100.00'),
      },
      {
        state: 'stated',
        amount: amount('23000.00'),
        price: null,
        cost: null,
        weight: amount('23000.00'),
      },
      { state: 'elided', cost: null },
    ],
    balance: { state: 'inferred', remainder: [amount('-20900.00')] },
  });
});

test.each<[string, LegDraft, SettledLeg]>([
  [
    'an amount',
    leg('X$5'),
    { state: 'invalid', field: 'amount', error: "unknown currency 'X$'", units: null },
  ],
  [
    'a cost',
    leg('AAPL 2', { ...LOT_DRAFT, basis: '105' }),
    {
      state: 'invalid',
      field: 'cost',
      error: 'amount needs a currency (e.g. A$100)',
      units: amount('2', 'AAPL'),
    },
  ],
])('settleLegs returns the fault of %s', (_, draft, expected) => {
  expect(settleLegs([draft], CURRENCIES)).toEqual({
    legs: [expected],
    balance: { state: 'invalid' },
  });
});

test('settleLegs sums past the digits a float holds', () => {
  const { balance } = settleLegs([leg('12345678901234567.89'), leg('0.01')], CURRENCIES);
  expect(balance).toEqual({ state: 'unbalanced', delta: [amount('12345678901234567.90')] });
});

test('a stored leg becomes its editor text', () => {
  expect(legText(amount('4.00', 'USD'), { total: amount('6.37') })).toBe('USD 4.00 @@ AUD 6.37');
  expect(legText(amount('4.00', 'USD'), null)).toBe('USD 4.00');
  expect(costDraft(LOT)).toEqual(LOT_DRAFT);
});

test('a cost and a price have labels', () => {
  expect(costText(LOT, AUD)).toBe('{ +A$105.00 · 2024-03-01 · "lot-a" }');
  expect(quoteText({ total: amount('6.37') }, AUD)).toBe('@@ +A$6.37');
});

test('liftCostBlock parts a block, and leaves a malformed one', () => {
  expect(liftCostBlock('2 AAPL {AUD 105.00, 2024-03-01, "lot-a"} @ A$110')).toEqual({
    amount: '2 AAPL @ A$110',
    cost: LOT_DRAFT,
  });
  expect(liftCostBlock('2 AAPL {A$105')).toBeNull();
  expect(liftCostBlock('2 AAPL')).toBeNull();
});

test('a spread takes its dates from the date box', () => {
  expect(defaultSpread('2026-06-12')).toEqual({ from: '2026-06-12', until: '2026-09-11' });
  expect(defaultSpread('12 June')).toBeNull();
  expect(spreadLabel('2026-06-12', '2026-09-30', '2026-06-12')).toBe('↳ 30 Sep 2026');
  expect(spreadLabel('2026-06-12', '2026-09-30', '12 June')).toBe('12 Jun 2026 ↳ 30 Sep 2026');
});

test('a metadata entry survives its row', () => {
  const entry: MetaEntryDto = {
    key: 'budgeted',
    value: { amount: amount('42.00') },
    mismatched: false,
  };
  const draft = seedMeta(entry, [metaKey('budgeted', 'amount')], 'USD');
  expect(settleMeta(draft, false)).toEqual({
    entry,
    blank: false,
    key_error: null,
    value_error: null,
  });
  expect(metaText(entry.value)).toBe('42.00 AUD');
});

test('settleMeta returns what is wrong with a row', () => {
  const draft = {
    ...seedMeta(null, [], 'AUD'),
    key: 'due date',
    ty: 'date',
    text: 'soon',
  } as const;
  expect(settleMeta(draft, false)).toEqual({
    entry: null,
    blank: false,
    key_error: "a metadata key may only contain letters, digits, '_' and '-', found ' '",
    value_error: 'not a date',
  });
});

test.each<[string, ReturnType<typeof previewTarget>]>([
  ['(30.00 / 4)', { value: '7.50' as DecimalString }],
  ['1,500', { value: null }],
  ['', { value: null }],
  ['1,50', { error: 'amount needs a decimal point (e.g. 1.50)' }],
  ['A$100', { error: "expected a number at 'A$100'" }],
])('previewTarget reads %j', (text, expected) => {
  expect(previewTarget(text)).toEqual(expected);
});

test.each<[AccountType, BudgetIntent]>([
  ['Expense', 'limit'],
  ['Income', 'goal'],
])('a budget on an account of the type %s starts as a %s', (type, intent) => {
  expect(defaultIntentFor(type)).toBe(intent);
});

test('a period survives its editor', () => {
  const defaults = {
    fyStartMonth: 7,
    fyStartDay: 1,
    fortnightlyAnchor: '2026-01-05',
  };
  const custom: Period = { type: 'custom', days: null, weeks: 2, months: null };
  const opened = periodDraft(custom, defaults);
  expect(readPeriod(opened)).toEqual({ period: custom });

  const fortnightly = switchPeriod(opened, 'fortnightly', custom, defaults);
  expect(readPeriod(fortnightly)).toEqual({
    period: { type: 'fortnightly', anchor: '2026-01-05' },
  });
  expect(readPeriod({ ...fortnightly, anchor: '' })).toEqual({
    error: 'Choose an anchor date.',
  });
});

const CATALOG: QueryCatalog = {
  accounts: [{ id: 'a1', path: ['Expenses', 'Food', 'Groceries'] }],
  tags: [],
  commodities: [],
  meta_keys: [{ key: 'payee', ty: 'text', mismatched: 0 }],
  archived: [],
};

/** The palette holding `marked` without its `|`, which stands at the caret. */
function typed(marked: string, input: Partial<PaletteInput> = {}): PaletteInput {
  const cursor = marked.indexOf('|');
  return {
    text: marked.slice(0, cursor) + marked.slice(cursor + 1),
    cursor,
    catalog_failed: false,
    today: '2026-10-04',
    stored: null,
    ...input,
  };
}

/** `placed` with a `|` at its caret. */
const marked = ({ text, cursor }: { text: string; cursor: number }) =>
  `${text.slice(0, cursor)}|${text.slice(cursor)}`;

test('analysePalette counts the offsets of a text as a string does', () => {
  const stored = { key: 'payee', needle: '', values: [{ value: 'Example Cafe', count: 3 }] };
  const input = typed('😀 @payee:ca| x', { stored });

  const view = analysePalette(input, new CatalogHandle(CATALOG));

  expect(input.text.slice(view.typed.start, view.typed.end)).toBe('ca');
  expect(view.segments.map((s) => [s.kind, s.text])).toEqual([
    ['text', '😀'],
    [null, ' '],
    ['key', '@payee:'],
    ['value', 'ca'],
    [null, ' '],
    ['text', 'x'],
  ]);
  expect(view.lookup).toEqual({ key: 'payee', needle: 'ca' });
  expect(view.suggestions).toEqual([
    { insert: '"Example Cafe"', label: 'Example Cafe', detail: '3 uses', is_account: false },
  ]);
});

test('analysePalette says whether the catalog is late or lost', () => {
  const hints = (catalog_failed: boolean) =>
    analysePalette(typed('account:Food|', { catalog_failed }), null).hints;
  expect(hints(false)).toEqual([
    { severity: 'hint', text: expect.stringMatching(/^Still loading/) },
  ]);
  expect(hints(true)).toEqual([
    { severity: 'hint', text: expect.stringMatching(/^Couldn't load/) },
  ]);
});

test('acceptSuggestion places the caret after the insert', () => {
  const catalog = new CatalogHandle(CATALOG);
  const input = typed('😀 account:Gro|c x');
  const placed = acceptSuggestion(input, catalog, 0);
  expect(placed && marked(placed)).toBe('😀 account:Groceries| x');
  expect(acceptSuggestion(input, catalog, 9)).toBeNull();
});

test.each<[string, string, EnterOutcome]>([
  ['commits a query', 'account:groc|', { commit: 'account:Groceries' }],
  ['commits a blank input as blank', ' |', { commit: '' }],
  ['keeps a query with an error', '😀 (x|', { edit: { text: '😀 (x', cursor: 5 } }],
])('enterPalette %s', (_, text, expected) => {
  expect(enterPalette(typed(text), new CatalogHandle(CATALOG), 0)).toEqual(expected);
});

test('a marker conflict crosses with its codes, and none crosses as null', () => {
  const usd = commodity('USD', '$');
  expect(firstConflict([usd, commodity('AUD', '$')])).toEqual({
    marker: '$',
    codes: ['USD', 'AUD'],
  });
  expect(firstConflict([usd])).toBeNull();
});

test('chartScale crosses spans as numbers and the domain as decimals', () => {
  const series = [['-10.50', '31.50']] as DecimalString[][];
  const expected: ChartScale = {
    zero: 0.25,
    min: '-10.50' as DecimalString,
    max: '31.50' as DecimalString,
    spans: [
      [
        { from: 0.25, to: 0 },
        { from: 0.25, to: 1 },
      ],
    ],
  };
  expect(chartScale(series, false)).toEqual(expected);
  expect(chartScale([], true)).toBeNull();
});

test('chartShares crosses as numbers, and a negative value as null', () => {
  expect(chartShares(['1', '3'] as DecimalString[])).toEqual([0.25, 0.75]);
  expect(chartShares(['-1'] as DecimalString[])).toBeNull();
});

test('percentText writes a fraction as a percentage', () => {
  expect(percentText('0.125' as DecimalString)).toBe('12.5%');
});
