import { describe, expect, it } from 'vitest';
import type { CommodityPatch } from '#lib/api/generated/contract.ts';
import { commodity } from '#lib/testing/definitions.ts';
import { changes, patched, withoutAlias } from './commodities.ts';

const USD = commodity('USD', '$', { aliases: ['US$'], name: 'US Dollar' });

describe('a patch', () => {
  it.each<[string, CommodityPatch, CommodityPatch | null]>([
    ['a new symbol', { symbol: 'U$' }, { symbol: 'U$' }],
    ['a cleared symbol', { symbol: null }, { symbol: null }],
    ['the stored symbol', { symbol: '$', decimals: 2 }, null],
    ['one change of two', { is_iso: true, decimals: 0 }, { decimals: 0 }],
    ['an added alias', { add_aliases: ['Y'] }, { add_aliases: ['Y'] }],
    ['a removed alias', { remove_aliases: ['US$'] }, { remove_aliases: ['US$'] }],
    ['an alias removed elsewhere too', { add_aliases: [], remove_aliases: ['Y'] }, null],
  ])('of %s sends only what changes', (_, patch, expected) => {
    expect(changes(USD, patch)).toEqual(expected);
  });

  it('shows the edited fields over the stored ones', () => {
    const patch = { symbol: 'U$', add_aliases: ['Y'], remove_aliases: ['US$'] };
    expect(patched(USD, patch)).toEqual({ ...USD, symbol: 'U$', aliases: ['Y'] });
  });

  it.each([
    ['stored', 'US$', { add_aliases: ['Y'], remove_aliases: ['US$'] }],
    ['staged', 'Y', { add_aliases: [], remove_aliases: [] }],
  ])('drops a %s alias', (_, alias, expected) => {
    expect(withoutAlias(USD, { add_aliases: ['Y'] }, alias)).toEqual(expected);
  });
});
