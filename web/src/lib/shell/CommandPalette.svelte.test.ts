import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { PaletteStore, providePalette } from '#lib/stores/palette.svelte.ts';
import Harness from '#lib/testing/Harness.svelte';
import { CatalogHandle } from '#lib/wasm.ts';
import CommandPalette from './CommandPalette.svelte';

beforeEach(() => {
  vi.stubGlobal('fetch', async () => Response.json({ value: [], warnings: [] }));
});
afterEach(() => vi.unstubAllGlobals());

const dialog = page.getByRole('dialog', { name: 'Command palette' });
const combobox = page.getByRole('combobox', { name: 'Search filters' });
const input = () => combobox.element() as HTMLInputElement;
const highlighted = () => document.querySelector('[role="option"][aria-selected="true"]');

/** The closed palette over a small ledger, and the opener that pages use. */
async function closedPalette() {
  const catalog = new CatalogHandle({
    accounts: [
      { id: 'a1', path: ['Expenses', 'Food', 'Groceries'] },
      { id: 'a2', path: ['Expenses', 'İstanbul Trip'] },
    ],
    tags: [],
    commodities: [],
    meta_keys: [],
    archived: [],
  });
  const palette = new PaletteStore();
  await render(Harness, {
    provide: () => {
      providePalette(palette);
      provideCatalog({ snapshot: catalog, failed: false, refresh: () => {} });
      provideFilter(
        new FilterStore(
          () => ({ pathname: '/', search: '' }),
          () => {},
          FALLBACK_PERIOD_DEFAULTS,
        ),
      );
    },
    component: CommandPalette,
    with: {},
  });
  return palette;
}

test.each(['Control', 'Meta'])('%s+K opens a blank palette and closes it', async (modifier) => {
  const palette = await closedPalette();
  palette.editChip('tag:me');
  await expect.element(combobox).toHaveValue('tag:me');

  await userEvent.keyboard(`{${modifier}>}k{/${modifier}}`);
  await expect.element(dialog).not.toBeInTheDocument();

  await userEvent.keyboard(`{${modifier}>}k{/${modifier}}`);
  await expect.element(combobox).toHaveFocus();
  await expect.element(combobox).toHaveValue('');
});

test('an edit opened over an open palette replaces its text, caret at the end', async () => {
  const palette = await closedPalette();
  palette.openBlank();
  await combobox.fill('coffee');

  palette.editQuery('tag:me 😀');

  await expect.element(combobox).toHaveValue('tag:me 😀');
  expect(input().selectionStart).toBe('tag:me 😀'.length);
});

test('a click on the backdrop closes the palette, and one inside it does not', async () => {
  const palette = await closedPalette();
  palette.openBlank();

  await page.getByTestId('palette-hint').click();
  await expect.element(dialog).toBeVisible();

  (dialog.element().parentElement as HTMLElement).click();
  await expect.element(dialog).not.toBeInTheDocument();
});

test('Tab leaves the caret after its insert, past an emoji', async () => {
  const palette = await closedPalette();
  palette.editQuery('😀 account:Gro x');
  await expect.element(combobox).toHaveFocus();
  await userEvent.keyboard('{ArrowLeft}{ArrowLeft}{Tab}');

  await expect.element(combobox).toHaveValue('😀 account:Groceries x');
  await expect.element(combobox).toHaveFocus();
  expect(input().selectionStart).toBe('😀 account:Groceries'.length);
});

test('the arrows stop at each end of the list, and typing starts it again', async () => {
  const palette = await closedPalette();
  palette.editQuery('status:');
  const rows = page.getByRole('option');
  await expect.element(rows.first()).toHaveAttribute('aria-selected', 'true');

  await userEvent.keyboard('{ArrowUp}');
  expect(highlighted()?.id).toBe('palette-opt-0');
  await userEvent.keyboard('{ArrowDown}'.repeat(20));
  await expect.poll(() => highlighted()?.id).toBe(`palette-opt-${rows.elements().length - 1}`);
  await expect
    .element(combobox)
    .toHaveAttribute('aria-activedescendant', highlighted()?.id ?? 'none');

  await userEvent.keyboard('u');
  await expect.poll(() => highlighted()?.id).toBe('palette-opt-0');
});

test('a caret that moves into another token highlights the first suggestion', async () => {
  const palette = await closedPalette();
  palette.editQuery('status: tag:');
  await expect.element(combobox).toHaveFocus();
  await userEvent.keyboard('{ArrowDown}');
  await expect.poll(() => highlighted()?.id).toBe('palette-opt-1');

  await userEvent.keyboard('{ArrowLeft>5/}');

  await expect.poll(() => highlighted()?.id).toBe('palette-opt-0');
  await expect
    .element(page.getByRole('option').first())
    .toHaveAttribute('data-insert', 'unreconciled');
});

test.each([
  ['account:gro', 'Expenses :: Food :: Groceries', 'Gro'],
  ['account:trip', 'Expenses :: İstanbul Trip', 'Trip'],
])('%s marks the typed text in the account path', async (query, path, marked) => {
  const palette = await closedPalette();
  palette.editQuery(query);
  await expect.element(page.getByRole('option')).toBeVisible();
  const row = page.getByRole('option').element();
  expect(row.textContent).toBe(path);
  expect(row.querySelector('mark')?.textContent).toBe(marked);
});
