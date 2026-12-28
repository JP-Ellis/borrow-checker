import { expect, test } from 'vitest';
import { assetNode, detailOf } from '#lib/testing/accounts.ts';
import { type AccountEdit, rebased } from './edits.ts';

const MONEY = { currencies: [], display: 'AUD' };
const BASE = detailOf(assetNode('Bank'));
/** The same account under a renamed parent. */
const MOVED = { ...BASE, path: 'Holdings :: Bank' };
const CHANGED = { ...BASE, description: 'Edited elsewhere', event_count: 2 };

const ERROR = { message: 'sibling clash', conflict: false };
const edit = (fields: AccountEdit['fields'], rest: Partial<AccountEdit> = {}): AccountEdit => ({
  base: BASE,
  fields,
  ...rest,
});

test.each<[string, typeof BASE, AccountEdit | undefined, AccountEdit]>([
  ['no edit takes the new account', CHANGED, undefined, { base: CHANGED, fields: {} }],
  [
    'an edit and its error outlast a reload',
    MOVED,
    edit({ name: 'Savings' }, { error: ERROR }),
    edit({ name: 'Savings' }, { base: MOVED, error: ERROR }),
  ],
  [
    'an edit of an account changed elsewhere keeps its base',
    CHANGED,
    edit({ name: 'Savings' }),
    edit({ name: 'Savings' }),
  ],
  [
    'an edit that changed nothing yields to the new account',
    CHANGED,
    edit({ description: ' ' }),
    { base: CHANGED, fields: {} },
  ],
  [
    'an edit the account already holds ends',
    CHANGED,
    edit({ description: 'Edited elsewhere' }, { error: ERROR }),
    { base: CHANGED, fields: {} },
  ],
  [
    'an unanswered save that ran leaves what was typed after it',
    CHANGED,
    edit(
      { description: 'Edited elsewhere', name: 'Savings' },
      { unanswered: { description: 'Edited elsewhere' }, error: ERROR },
    ),
    { base: CHANGED, fields: { name: 'Savings' } },
  ],
])('%s', (_, stored, staged, expected) => {
  expect(rebased(stored, staged, MONEY)).toEqual(expected);
});
