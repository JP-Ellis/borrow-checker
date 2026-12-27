import { expect, test } from 'vitest';
import { canConfirm, type Preview, postingsAfter, sendsCascade } from './preview.ts';

const UNDATED: Preview = { state: 'undated' };
const LOADING: Preview = { state: 'loading' };
const FAILED: Preview = { state: 'failed', message: 'offline' };
const NONE: Preview = { state: 'ready', cascade: [] };
const TWO: Preview = {
  state: 'ready',
  cascade: [
    { id: 'b', name: 'Spare' },
    { id: 'c', name: 'Travel' },
  ],
};

test.each<[string, Preview, boolean, boolean]>([
  ['no date', UNDATED, true, false],
  ['loading', LOADING, true, false],
  ['failed', FAILED, false, true],
  ['no cascade', NONE, false, true],
  ['no cascade, ticked', NONE, true, true],
  ['cascade, unticked', TWO, false, false],
  ['cascade, ticked', TWO, true, true],
])('canConfirm: %s', (_, preview, ticked, expected) => {
  expect(canConfirm(preview, ticked)).toBe(expected);
});

test.each<[string, Preview, boolean, boolean]>([
  ['failed, ticked', FAILED, true, false],
  ['no cascade, ticked', NONE, true, false],
  ['cascade, unticked', TWO, false, false],
  ['cascade, ticked', TWO, true, true],
])('sendsCascade: %s', (_, preview, ticked, expected) => {
  expect(sendsCascade(preview, ticked)).toBe(expected);
});

test.each([
  [0, null],
  [1, '1 posting falls after 2026-10-31'],
  [3, '3 postings fall after 2026-10-31'],
])('postingsAfter: %i', (count, expected) => {
  expect(postingsAfter(count, '2026-10-31')).toBe(expected);
});
