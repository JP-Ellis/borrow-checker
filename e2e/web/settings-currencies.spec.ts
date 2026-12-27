/**
 * Settings → Currencies: edits stay staged until Save, Discard drops them, a
 * marker shared by two currencies blocks Save, and a currency in use cannot be
 * deleted. The seed's postings are in AUD.
 */
import type { Locator, Page } from '@playwright/test';

import { type App, expect, test } from './support/app.js';

async function openCurrencies(page: Page): Promise<void> {
  await page.getByRole('navigation', { name: 'main navigation' })
    .getByRole('link', { name: 'settings', exact: true }).click();
  await expect(page).toHaveURL((url) => url.pathname === '/settings');
  await page.getByTestId('settings-nav-currencies').click();
  await expect(rows(page).first()).toBeVisible();
}

function rows(page: Page): Locator {
  return page.getByTestId('currency-row');
}

/** The code in each row, in order. */
function codes(page: Page): Promise<string[]> {
  return page.getByTestId('currency-code').evaluateAll((inputs) =>
    inputs.map((input) => (input as HTMLInputElement).value));
}

/** The row of the currency `code`. */
async function row(page: Page, code: string): Promise<Locator> {
  const index = (await codes(page)).indexOf(code);
  expect(index, `row for ${code}`).toBeGreaterThanOrEqual(0);
  return rows(page).nth(index);
}

function saveButton(page: Page): Locator {
  return page.getByTestId('currency-save');
}

/** Asserts that the save bar is open, or retracted to nothing. */
async function expectSaveBar(page: Page, open: boolean): Promise<void> {
  const height = async () => (await page.getByTestId('currency-savebar').boundingBox())?.height ?? 0;
  if (open) await expect.poll(height).toBeGreaterThan(0);
  else await expect.poll(height).toBe(0);
}

/** The stored currencies' symbols, by code. */
function storedSymbols(app: App): Record<string, string | null> {
  const { value } = JSON.parse(app.cli('commodity', 'list', '--json')) as {
    value: { code: string; symbol: string | null }[];
  };
  return Object.fromEntries(value.map(({ code, symbol }) => [code, symbol]));
}

test.beforeEach(async ({ page }) => {
  await page.goto('/');
  await openCurrencies(page);
});

test('the panel lists the default currencies', async ({ page }) => {
  await expect(rows(page)).toHaveCount(9);
  expect(await codes(page)).toEqual(expect.arrayContaining(['USD', 'AUD', 'EUR']));
});

test('an added currency is stored and still listed after leaving the page', async ({ page, app }) => {
  await expectSaveBar(page, false);
  await page.getByTestId('currency-add').click();
  const added = rows(page).last();
  await added.getByTestId('currency-code').fill('NZD');
  await added.getByTestId('currency-symbol').fill('NZ$');
  await expectSaveBar(page, true);
  await saveButton(page).click();
  await expectSaveBar(page, false);
  expect(storedSymbols(app)).toHaveProperty('NZD', 'NZ$');

  await page.getByRole('navigation', { name: 'main navigation' })
    .getByRole('link', { name: 'accounts', exact: true }).click();
  await expect(page).toHaveURL((url) => url.pathname === '/accounts');
  await openCurrencies(page);
  await expect(rows(page)).toHaveCount(10);
  await expect((await row(page, 'NZD')).getByTestId('currency-symbol')).toHaveValue('NZ$');
});

test('a save keeps the fields the panel does not show', async ({ page, app }) => {
  app.cli('commodity', 'create', 'ACME', '--no-iso', '--name', 'Acme Ltd', '--exchange', 'ASX',
    '--description', 'Ordinary shares', '--active-from', '2020-01-01');
  await page.reload();
  await openCurrencies(page);
  await (await row(page, 'ACME')).getByTestId('currency-symbol').fill('AC');
  await saveButton(page).click();
  await expectSaveBar(page, false);

  const { value } = JSON.parse(app.cli('commodity', 'list', '--json')) as { value: { code: string }[] };
  expect(value.find(({ code }) => code === 'ACME')).toMatchObject({
    symbol: 'AC',
    name: 'Acme Ltd',
    exchange: 'ASX',
    description: 'Ordinary shares',
    active_from: '2020-01-01',
  });
});

test('Discard restores an edited field', async ({ page }) => {
  const symbol = (await row(page, 'USD')).getByTestId('currency-symbol');
  const original = await symbol.inputValue();
  expect(original).not.toBe('ZZZ');

  await symbol.fill('ZZZ');
  await expect(symbol).toHaveValue('ZZZ');
  await expectSaveBar(page, true);
  await page.getByTestId('currency-discard').click();
  await expect(symbol).toHaveValue(original);
  await expectSaveBar(page, false);
});

test('an alias that another currency uses blocks Save', async ({ page }) => {
  // `$` is the symbol of USD.
  const alias = (await row(page, 'AUD')).getByTestId('currency-alias-input');
  await alias.fill('$');
  await alias.press('Enter');

  await expect(page.getByTestId('currency-conflict')).toContainText('$');
  await expect(saveButton(page)).toBeDisabled();
  await page.getByTestId('currency-discard').click();
  await expectSaveBar(page, false);
  await expect(page.getByTestId('currency-conflict')).toHaveText('');
});

test('deleting a currency in use is refused on Save', async ({ page, app }) => {
  const aud = await row(page, 'AUD');
  await aud.getByTestId('currency-delete').click();
  await expect(aud).toHaveAttribute('data-deleted', 'true');
  await expect(aud.getByTestId('currency-undo')).toBeVisible();
  expect(await codes(page)).toContain('AUD');
  await expect(saveButton(page)).toBeEnabled();

  await saveButton(page).click();
  await expect(page.getByTestId('currency-banner')).toContainText('AUD');
  expect(storedSymbols(app)).toHaveProperty('AUD');
  await expect(await row(page, 'AUD')).toHaveAttribute('data-deleted', 'false');
});
