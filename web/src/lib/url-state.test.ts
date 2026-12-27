import { describe, expect, test } from 'vitest';
import type { Period } from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS as FALLBACK, periodFromName } from '#lib/period.ts';
import {
  type DisplayWindow,
  latestWindow,
  mirrorEntry,
  parseSearch,
  restoreMessage,
  searchOf,
  shouldReplay,
  toSearch,
  transactionLinkState,
  type UrlState,
  withoutTx,
} from '#lib/url-state.ts';

const ALL_TIME: DisplayWindow = { kind: 'all_time' };

function monthly(start: string): DisplayWindow {
  return { kind: 'period', period: { type: 'monthly' }, start };
}

function state(fields: Partial<UrlState>): UrlState {
  return { query: '', window: ALL_TIME, tx: null, pageParams: [], ...fields };
}

describe('toSearch', () => {
  test.each([
    ['empty', state({}), ''],
    ['a query', state({ query: 'tag:work' }), '?q=tag%3Awork'],
    ['a window', state({ window: monthly('2025-12-01') }), '?period=monthly&start=2025-12-01'],
    [
      'both',
      state({ query: 'tag:work', window: monthly('2025-12-01') }),
      '?q=tag%3Awork&period=monthly&start=2025-12-01',
    ],
    ['a blank query', state({ query: '   ' }), ''],
    [
      'every punctuation mark in a query',
      state({ query: "-_.!~*'()" }),
      '?q=%2D%5F%2E%21%7E%2A%27%28%29',
    ],
    ['the unreserved marks in a tx', state({ tx: "a-_.~!*'()" }), '?tx=a-_.~%21%2A%27%28%29'],
    ['half a surrogate pair', state({ query: 'a\ud83d' }), '?q=a%EF%BF%BD'],
    [
      'a filter beside page parameters',
      state({ query: 'tag:work', pageParams: ['profile=mock-bank'] }),
      '?q=tag%3Awork&profile=mock-bank',
    ],
  ])('writes %s', (_, input, expected) => {
    expect(toSearch(input)).toBe(expected);
  });
});

describe('parseSearch', () => {
  test.each([
    'a & b',
    '#tag',
    'amount:>=1+2',
    '100%',
    '@payee:"Coffee & Co"',
    'café 東京',
    '\ufeffmarked',
    'meta:k=v',
    '(open',
  ])('round-trips the query %j', (query) => {
    const original = state({ query });
    expect(parseSearch(toSearch(original), FALLBACK)).toEqual({ state: original, canonical: true });
  });

  test.each([
    'weekly',
    'fortnightly',
    'monthly',
    'quarterly',
    'financial_quarter',
    'financial_year',
    'calendar_year',
  ])('round-trips a %s window', (name) => {
    const defaults = { ...FALLBACK, fortnightlyAnchor: '2000-01-03' };
    const period = periodFromName(name, defaults) as Period;
    const original = state({ window: latestWindow(period, '2025-12-15') });
    const search = toSearch(original);
    expect(search).toContain(`period=${name}&`);
    expect(parseSearch(search, defaults)).toEqual({ state: original, canonical: true });
  });

  test.each([
    ['an unknown period', '?period=hourly&start=2025-12-01', state({})],
    ['a period without a start', '?period=monthly', state({})],
    ['a start without a period', '?start=2025-12-01', state({})],
    ['a bad date', '?period=monthly&start=2025-13-01', state({})],
    [
      'a start inside its period',
      '?period=monthly&start=2025-12-15',
      state({ window: monthly('2025-12-01') }),
    ],
    ['a fortnight with no anchor', '?period=fortnightly&start=2026-03-02', state({})],
    ['an unescaped colon', '?q=tag:work', state({ query: 'tag:work' })],
    ['a plus', '?q=tag%3Awork+booking', state({ query: 'tag:work booking' })],
    ['a lone percent sign', '?q=100%', state({ query: '100%' })],
    ['a cut-off escape', '?q=%E0%A4%A', state({ query: '\ufffd%A' })],
    [
      'a page parameter first',
      '?profile=mock-bank&q=x',
      state({ query: 'x', pageParams: ['profile=mock-bank'] }),
    ],
    [
      'reordered parameters',
      '?start=2025-12-01&period=monthly',
      state({ window: monthly('2025-12-01') }),
    ],
    [
      'a tx before the window',
      '?tx=abc&profile=mock-bank&start=2026-03-01&period=monthly',
      state({ window: monthly('2026-03-01'), tx: 'abc', pageParams: ['profile=mock-bank'] }),
    ],
    ['an empty tx', '?tx=', state({})],
  ])('reads %s and reports it as not canonical', (_, search, expected) => {
    expect(parseSearch(search, FALLBACK)).toEqual({ state: expected, canonical: false });
  });

  test.each([
    '',
    '?profile=mock-bank',
    '?q=tag%3Awork&batch=import_batch_1&discard=1',
    '?backup=%2Fbackups%2Fledger.sqlite&section=backup',
    '?tx=abc',
    '?period=monthly&start=2026-03-01&tx=abc',
  ])('keeps the canonical %j', (search) => {
    const parsed = parseSearch(search, FALLBACK);
    expect(parsed.canonical).toBe(true);
    expect(toSearch(parsed.state)).toBe(search);
  });

  test.each([
    ['?', ''],
    ['q=x', 'x'],
  ])('needs no parameters or question mark: %j', (search, query) => {
    expect(parseSearch(search, FALLBACK)).toEqual({ state: state({ query }), canonical: true });
  });

  test.each([
    [
      'the configured financial year',
      { ...FALLBACK, fyStartMonth: 1 },
      '?period=financial_year&start=2026-01-01',
      { type: 'financial_year', start_month: 1, start_day: 1 },
    ],
    [
      // Two fortnights after the anchor.
      'the configured anchor',
      { ...FALLBACK, fortnightlyAnchor: '2026-03-02' },
      '?period=fortnightly&start=2026-03-30',
      { type: 'fortnightly', anchor: '2026-03-02' },
    ],
  ])('completes a period from %s', (_, defaults, search, period) => {
    const parsed = parseSearch(search, defaults);
    expect(parsed.canonical).toBe(true);
    expect(parsed.state.window).toMatchObject({ period });
  });
});

test.each([
  ['a period moves to the date', monthly('2026-01-01'), monthly('2026-03-01')],
  ['all time becomes the month', ALL_TIME, monthly('2026-03-01')],
  [
    'a quarter moves to the date',
    latestWindow({ type: 'quarterly' }, '2025-01-01'),
    { kind: 'period', period: { type: 'quarterly' }, start: '2026-01-01' } as const,
  ],
])('a transaction link covers the date: %s', (_, window, expected) => {
  const current = state({ query: 'tag:work', window, pageParams: ['profile=mock-bank'] });
  expect(transactionLinkState(current, 'abc', '2026-03-15')).toEqual(
    state({ query: 'tag:work', window: expected, tx: 'abc' }),
  );
});

test.each([
  ['/', '', '/'],
  ['/accounts/7', 'q=x', '/accounts/7?q=x'],
  ['/accounts/7', '?q=x', '/accounts/7?q=x'],
  ['/__test/chips', 'q=x', null],
  ['/__test', '', null],
  ['/__testing', '', '/__testing'],
])('mirrorEntry(%j, %j) is %j', (pathname, search, expected) => {
  expect(mirrorEntry(pathname, search)).toBe(expected);
});

test.each([
  ['a cold start', '/', '', '/accounts/7?q=x', false, '/accounts/7?q=x'],
  ['a reload at the root', '/', '', '/accounts/7?q=x', true, null],
  ['nothing saved', '/', '', null, false, null],
  ['a saved root', '/', '', '/', false, null],
  ['a deep link', '/accounts/7', '', '/budget', false, null],
  ['a root with a search', '/', 'q=x', '/budget', false, null],
  ['a protocol-relative URL', '/', '', '//example.com/', false, null],
  ['a full URL', '/', '', 'https://example.com/', false, null],
  ['a backslash host', '/', '', '/\\evil.example', false, null],
  ['a QA page', '/', '', '/__test/chips', false, null],
  ['the QA index with a search', '/', '', '/__test?q=x', false, null],
  ['a QA lookalike', '/', '', '/__testing', false, '/__testing'],
])('shouldReplay on %s', (_, pathname, search, saved, tabSeen, expected) => {
  expect(shouldReplay(pathname, search, saved, tabSeen)).toBe(expected);
});

test.each([
  ['nothing', state({}), null],
  ['a query', state({ query: 'tag:work' }), 'Restored filter: tag:work'],
  ['a window', state({ window: monthly('2025-12-01') }), 'Restored filter: December 2025'],
  [
    'both',
    state({ query: 'tag:work', window: monthly('2025-12-01') }),
    'Restored filter: tag:work · December 2025',
  ],
])('restoreMessage names %s', (_, restored, expected) => {
  expect(restoreMessage(restored)).toBe(expected);
});

test('withoutTx keeps everything else', () => {
  const search = '?q=x&period=monthly&start=2026-03-01&tx=abc&profile=mock-bank';
  expect(toSearch(withoutTx(parseSearch(search, FALLBACK).state))).toBe(
    '?q=x&period=monthly&start=2026-03-01&profile=mock-bank',
  );
});

test.each([
  ['/accounts/7?q=x', 'q=x'],
  ['/accounts/7', ''],
])('searchOf reads %s', (location, expected) => {
  expect(searchOf(location)).toBe(expected);
});
