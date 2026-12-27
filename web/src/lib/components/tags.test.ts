import { expect, test } from 'vitest';
import type { TagInfo } from '#lib/api/generated/contract.ts';
import { filterTags, newTagPath } from './tags.ts';

const ALICE = { id: 't1', path: 'person:alice' };
const BOB = { id: 't2', path: 'person:bob' };
const FOOD = { id: 't3', path: 'category:food' };
const KNOWN = [ALICE, BOB, FOOD];

test.each<[query: string, chosen: TagInfo[], expected: TagInfo[]]>([
  ['', [], KNOWN],
  ['', [ALICE], [BOB, FOOD]],
  ['BOB', [], [BOB]],
  ['person', [ALICE, FOOD], [BOB]],
  ['', [{ id: 't1', path: 'person:alice-old' }], [BOB, FOOD]],
  ['zzz', [], []],
])('tags matching %j with %j chosen', (query, chosen, expected) => {
  expect(filterTags(KNOWN, query, chosen)).toEqual(expected);
});

test.each([
  ['person:alice', null],
  ['  person:alice  ', null],
  ['person:charlie', 'person:charlie'],
  ['Person:Alice', 'Person:Alice'],
  ['  ', null],
])('%j would create %j', (query, path) => {
  expect(newTagPath(KNOWN, query)).toBe(path);
});
