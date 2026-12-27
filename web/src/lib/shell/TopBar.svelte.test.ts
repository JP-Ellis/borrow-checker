import { expect, test } from 'vitest';
import { page } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { FilterStore, type HistoryMode, provideFilter } from '#lib/stores/filter.svelte.ts';
import { NewTransactionStore, provideNewTransaction } from '#lib/stores/new-transaction.svelte.ts';
import { PaletteStore, providePalette } from '#lib/stores/palette.svelte.ts';
import Harness from '#lib/testing/Harness.svelte';
import TopBar from './TopBar.svelte';

/** The top bar at `url`. Its writes move the location and are listed in `writes`. */
async function topBar(url: string) {
  let location = $state.raw(new URL(url, 'http://localhost'));
  const writes: [url: string, history: HistoryMode][] = [];
  const filter = new FilterStore(
    () => location,
    (next, history) => {
      writes.push([next, history]);
      location = new URL(next, location);
    },
    FALLBACK_PERIOD_DEFAULTS,
  );
  const props = {
    get pathname() {
      return location.pathname;
    },
  };
  const palette = new PaletteStore();
  await render(Harness, {
    provide: () => {
      provideFilter(filter);
      providePalette(palette);
      provideNewTransaction(new NewTransactionStore());
      provideCatalog({ snapshot: null, failed: false, refresh: () => {} });
    },
    component: TopBar,
    with: props,
  });
  return { filter, writes, palette };
}

test('removing a chip keeps the rest of the query and the window', async () => {
  const { writes } = await topBar(
    '/budget?q=tag%3Ame%20amazon&period=monthly&start=2026-03-01&tx=abc',
  );
  const chips = page.getByTestId('filter-chips');

  await chips.getByRole('button', { name: 'remove tag:me filter' }).click();

  await expect.element(chips.getByRole('button', { name: 'edit amazon filter' })).toBeVisible();
  await expect.element(chips.getByText('tag:me')).not.toBeInTheDocument();
  expect(writes).toEqual([['/budget?q=amazon&period=monthly&start=2026-03-01', 'push']]);

  await chips.getByRole('button', { name: 'remove amazon filter' }).click();
  await expect.element(chips).not.toBeInTheDocument();
});

test('links keep a query that does not parse as typed', async () => {
  await topBar('/?q=tag%3A%28');
  await expect
    .element(page.getByTestId('nav-budget'))
    .toHaveAttribute('href', '/budget?q=tag%3A%28');
});

test('the overflow menu closes on a change of page and on a click inside it', async () => {
  const { filter } = await topBar('/');
  const menu = document.querySelector<HTMLElement>('#bc-nav-more');
  if (menu === null) throw new Error('no overflow menu');
  const isOpen = () => menu.matches(':popover-open');

  menu.showPopover();
  filter.open('/budget', filter.current, 'push');
  await expect.poll(isOpen).toBe(false);

  menu.showPopover();
  expect(isOpen()).toBe(true);
  menu.click();
  expect(isOpen()).toBe(false);
});

test('the folded chips close when the palette opens, and not when one is removed', async () => {
  const { palette } = await topBar('/?q=tag%3Ame%20amazon');
  // Vitest's browser is phone-sized, so the chips are folded.
  await page.getByTestId('filter-more').click();
  const folded = page.getByTestId('filter-more-chips');

  await folded.getByRole('button', { name: 'remove tag:me filter' }).click();
  await expect.element(folded.getByText('tag:me')).not.toBeInTheDocument();
  await expect.element(folded).toBeVisible();

  await folded.getByRole('button', { name: 'edit amazon filter' }).click();
  await expect.element(folded).not.toBeVisible();
  expect(palette.edit).toEqual({ target: { kind: 'conjunct', text: 'amazon' }, text: 'amazon' });
});
