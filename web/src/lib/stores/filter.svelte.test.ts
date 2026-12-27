import { expect, test, vi } from 'vitest';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { FilterStore } from './filter.svelte.ts';

test('only a write that changes the state navigates', () => {
  const navigate = vi.fn();
  const location = { pathname: '/accounts/abc', search: '?q=tag%3Ame&tx=t1' };
  const filter = new FilterStore(() => location, navigate, FALLBACK_PERIOD_DEFAULTS);

  filter.set({ ...filter.current }, 'push');
  expect(navigate).not.toHaveBeenCalled();

  filter.clearTx();
  expect(navigate).toHaveBeenCalledExactlyOnceWith('/accounts/abc?q=tag%3Ame', 'replace');
});
