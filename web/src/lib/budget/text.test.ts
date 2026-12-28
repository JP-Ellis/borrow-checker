import { expect, test } from 'vitest';
import { amount } from '#lib/testing/accounts.ts';
import {
  removalEffect,
  tagChip,
  unbudgetedByRoot,
  unvaluedLabel,
  verdictCounts,
  verdictLine,
} from './text.ts';

test('unvalued spend is listed with its currency codes', () => {
  expect(unvaluedLabel([])).toBeNull();
  expect(unvaluedLabel([amount('5.00', 'USD'), amount('0.5', 'BTC')])).toBe(
    'excludes 5.00 USD, 0.5 BTC',
  );
});

test('the unbudgeted totals of one root gather under it', () => {
  const [aud, usd, income] = [amount('300.00'), amount('123.00', 'USD'), amount('-50.00')];
  expect(
    unbudgetedByRoot([
      ['Expenses', aud],
      ['Expenses', usd],
      ['Income', income],
    ]),
  ).toEqual([
    { root: 'Expenses', amounts: [aud, usd] },
    { root: 'Income', amounts: [income] },
  ]);
});

test.each<[red: number, warn: number, green: number, line: string, verdicts: string[]]>([
  [3, 2, 14, '3 red · 2 warn · 14 ok', ['bad', 'warn', 'good']],
  [0, 0, 5, '5 ok', ['good']],
  [1, 0, 0, '1 red', ['bad']],
  [0, 0, 0, 'no verdicts', []],
])('%i red, %i warn and %i green read %j', (red, warn, green, line, verdicts) => {
  const counts = { red, warn, green };
  expect(verdictLine(counts)).toBe(line);
  expect(verdictCounts(counts).map(({ verdict }) => verdict)).toEqual(verdicts);
});

test.each([
  [0, 'The budget then starts on 2026-03-01 and counts nothing before that.'],
  [1, 'The revision from 2026-01-01 then continues until 2026-05-01.'],
  [2, 'The revision from 2026-03-01 then continues with no end date.'],
])('removing revision %i of three: %s', (index, effect) => {
  const revisions = [
    { effective_from: '2026-01-01', reign_end: '2026-03-01' },
    { effective_from: '2026-03-01', reign_end: '2026-05-01' },
    { effective_from: '2026-05-01', reign_end: null },
  ];
  expect(removalEffect(revisions, index)).toBe(effect);
});

test.each<
  [name: string, label: string, tag: string | null, parent: string | null, chip: string | null]
>([
  ['a whole path', 'person:a', 'person:a', 'acct', '#person:a'],
  ['a path below the parent’s tag', 'a', 'person:a', 'acct', '#a'],
  ['an account and a tag', 'Dining #household', 'household', 'acct', null],
  ['a revision’s name', 'Treats', 'household', 'acct', null],
  ['part of a segment', 'a', 'person:anna', 'acct', null],
  ['the end of a segment', 'na', 'person:anna', 'acct', null],
  ['another account', 'household', 'household', 'food', null],
  ['a type root', 'household', 'household', null, null],
  ['no filter', 'Groceries', null, 'acct', null],
])('%s: the label %j of the tag %j', (_, label, tag, parent, chip) => {
  const tag_filter = tag === null ? null : { id: 't', path: tag };
  expect(
    tagChip(
      { label, tag_filter, account_id: 'acct' },
      parent === null ? null : { account_id: parent },
    ),
  ).toBe(chip);
});
