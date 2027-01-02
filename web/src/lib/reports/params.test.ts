import { expect, test } from 'vitest';
import type {
  ReportParam,
  ReportParamKind,
  ReportParamSpec,
  ReportParamValue,
} from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { parseSearch } from '#lib/url-state.ts';
import {
  accountPath,
  effectiveValue,
  paramsFromQuery,
  reportHref,
  unreadParams,
} from './params.ts';

function spec(
  key: string,
  kind: ReportParamKind,
  fallback: ReportParamValue | null = null,
): ReportParamSpec {
  return { key, label: key, required: false, kind, default: fallback };
}

const STATEMENT = spec(
  'statement',
  { choice: [{ value: '2026-12', label: 'December' }] },
  { choice: '2026-12' },
);
const WINDOW = { range: { from: '2026-11-16', until: '2026-12-16' } };
const ODD_KEY = 'a & b=c%';

const SPECS = [
  STATEMENT,
  spec('note', 'text'),
  spec('day', 'date'),
  spec('window', 'range'),
  spec('flag', 'boolean'),
  spec('account', 'account'),
  spec('tag', 'tag'),
  spec(ODD_KEY, 'text'),
];

test.each<[string, string, ReportParamValue]>([
  ['a choice', 'p.statement=2026-11&q=tag:alex', { choice: '2026-11' }],
  ['a text, spaces included', 'p.note=+a+b', { text: ' a b' }],
  ['an empty text', 'p.note=', { text: '' }],
  ['a date', 'p.day=2026-12-16', { date: '2026-12-16' }],
  ['a range', 'p.window=2026-11-16..2026-12-16', WINDOW],
  [
    'a range the server refuses',
    'p.window=2026-12-16..2026-11-16',
    { range: { from: '2026-12-16', until: '2026-11-16' } },
  ],
  ['a true flag', 'p.flag=true', { boolean: true }],
  ['a false flag', 'p.flag=false', { boolean: false }],
  ['an account', 'p.account=Assets:Bank', { account: 'Assets:Bank' }],
  ['a tag', 'p.tag=trip:example', { tag: 'trip:example' }],
])('%s is read', (_, search, value) => {
  const query = new URLSearchParams(search);
  expect(paramsFromQuery(SPECS, query).map((param) => param.value)).toEqual([value]);
  expect(unreadParams(SPECS, query)).toEqual([]);
});

test.each([
  ['p.window=2026-11-16', 'window'],
  ['p.window=2026-11-16..2026-02-30', 'window'],
  ['p.window=2026-11-16..2026-12-16..2026-12-17', 'window'],
  ['p.day=16/12/2026', 'day'],
  ['p.flag=yes', 'flag'],
  ['p.account=', 'account'],
  ['p.tag=', 'tag'],
  ['p.nope=1', 'nope'],
])('%s is left out and named', (search, key) => {
  const query = new URLSearchParams(search);
  expect(paramsFromQuery(SPECS, query)).toEqual([]);
  expect(unreadParams(SPECS, query)).toEqual([key]);
});

test.each<[string, string, ReportParam[], string, string]>([
  [
    'writes a value equal to the default and keeps other keys',
    'split',
    [{ key: 'statement', value: { choice: '2026-12' } }],
    'q=x',
    '/reports/split?q=x&p.statement=2026-12',
  ],
  [
    'replaces the values of before',
    'split',
    [{ key: 'flag', value: { boolean: false } }],
    'p.statement=2026-11&p.nope=1',
    '/reports/split?p.flag=false',
  ],
  ['encodes the name', 'my report', [], '', '/reports/my%20report'],
])('an address %s', (_, name, values, current, href) => {
  expect(reportHref(name, values, new URLSearchParams(current))).toBe(href);
});

test('a repeated key gives its first value, once, and is named', () => {
  const query = new URLSearchParams('p.note=a&p.note=b');
  const twice = [spec('note', 'text'), spec('note', 'text')];
  expect(paramsFromQuery(twice, query)).toEqual([{ key: 'note', value: { text: 'a' } }]);
  expect(unreadParams(twice, query)).toEqual(['note']);
});

test('an address gives back the values it was made from', () => {
  const values: ReportParam[] = [
    { key: 'statement', value: { choice: '2026-11' } },
    { key: 'window', value: WINDOW },
    { key: 'account', value: { account: 'Assets:Bank & Co' } },
    { key: ODD_KEY, value: { text: '100% <b>+1</b> #x' } },
  ];
  const href = reportHref('split', values, new URLSearchParams());
  expect(paramsFromQuery(SPECS, new URL(href, 'http://localhost').searchParams)).toEqual(values);
});

test('an address spells the filter as the shell does and drops the transaction to open', () => {
  const current = new URLSearchParams({
    q: "pay-day (Alex's)",
    period: 'monthly',
    start: '2026-12-01',
    tx: 'wax',
  });
  const values: ReportParam[] = [{ key: 'note', value: { text: 'x' } }];
  const { search } = new URL(reportHref('split', values, current), 'http://localhost');
  const { state, canonical } = parseSearch(search, FALLBACK_PERIOD_DEFAULTS);
  expect(canonical).toBe(true);
  expect(state).toMatchObject({
    query: "pay-day (Alex's)",
    window: { period: { type: 'monthly' }, start: '2026-12-01' },
    tx: null,
    pageParams: ['p.note=x'],
  });
});

test('a given value wins over the default', () => {
  const given = [{ key: 'statement', value: { choice: '2026-11' } }];
  expect(effectiveValue(STATEMENT, given)).toEqual({ choice: '2026-11' });
  expect(effectiveValue(STATEMENT, [])).toEqual({ choice: '2026-12' });
  expect(effectiveValue(spec('note', 'text'), given)).toBeNull();
});

test('an account is named by its colon path', () => {
  expect(accountPath({ id: 'a1', name: 'Assets :: Bank :: Joint' })).toBe('Assets:Bank:Joint');
});
