import { expect, test } from 'vitest';
import type { TagInfo } from '#lib/api/generated/contract.ts';
import { tagOptions } from './tag-options.ts';

const ALICE = { id: 't1', path: 'person:alice' };
const BOB = { id: 't2', path: 'person:bob' };
const GONE = { id: 'gone', path: 'old:tag' };

test.each<[string, TagInfo[], TagInfo | null, TagInfo[]]>([
  ['nothing selected', [ALICE, BOB], null, [ALICE, BOB]],
  ['a selection before the tags load', [], GONE, [GONE]],
  ['a selection the tags lack', [ALICE, BOB], GONE, [ALICE, BOB, GONE]],
  // The selection can hold the path from before a rename.
  ['a selection under its old path', [ALICE, BOB], { ...ALICE, path: 'person:al' }, [ALICE, BOB]],
])('%s', (_, known, selected, options) => {
  expect(tagOptions(known, selected)).toEqual(options);
});
