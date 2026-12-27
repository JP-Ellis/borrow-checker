/**
 * The register and the dashboard share one display window, which the period
 * control in the register header drives. The figures come from
 * `crates/bc-seed/src/fixture.rs`, which dates its rows by month offset, so
 * they hold on any day.
 */
import type { Page } from '@playwright/test';

import { dashboard, rows, stat } from './support/accounts.js';
import { expect, test } from './support/app.js';
import { openAccount } from './support/nav.js';
import { register } from './support/query.js';

/** The period control's label for the month `n` months before this one, e.g. `June 2026`. */
function monthLabel(n: number): string {
  const now = new Date();
  return new Date(now.getFullYear(), now.getMonth() - n, 1)
    .toLocaleDateString('en-US', { month: 'long', year: 'numeric' });
}

/** What both surfaces show for one window. */
interface Shown {
  label: string;
  count: number;
  inflow: string;
  outflow: string;
  closing: string;
}

/** Asserts that the register and the dashboard both show `shown`. */
async function expectWindow(page: Page, shown: Shown): Promise<void> {
  await expect(register(page).getByText(shown.label, { exact: true })).toBeVisible();
  await expect(rows(page)).toHaveCount(shown.count);
  for (const [name, figure] of [
    ['transactions', String(shown.count)],
    ['inflow', shown.inflow],
    ['outflow', shown.outflow],
  ] as const) {
    await expect(stat(page, name).getByText(figure, { exact: true })).toBeVisible();
    await expect(stat(page, name).getByText(shown.label, { exact: true })).toBeVisible();
  }
  await expect(page.getByTestId('dashboard-balance')).toHaveText(shown.closing);
}

test('stepping the period moves the register and the dashboard together', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  await register(page).getByRole('combobox', { name: 'period' }).selectOption('monthly');

  const current: Shown = {
    label: monthLabel(0), count: 4, inflow: 'A$5,200.00', outflow: 'A$465.00', closing: '+A$25,870.50',
  };
  await expectWindow(page, current);

  await register(page).getByRole('button', { name: 'previous period' }).click();
  await expectWindow(page, {
    label: monthLabel(1), count: 7, inflow: 'A$5,200.00', outflow: 'A$2,499.00', closing: '+A$21,135.50',
  });

  await register(page).getByRole('button', { name: 'next period' }).click();
  await expectWindow(page, current);
});

test('a coarser period widens the register and the dashboard', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  const period = register(page).getByRole('combobox', { name: 'period' });
  await period.selectOption('monthly');
  await expect(rows(page)).toHaveCount(4);

  await period.selectOption('quarterly');

  // The quarter so far holds this month and the zero to two months before it.
  const month = new Date().getMonth();
  const count = [4, 4 + 7, 4 + 7 + 8][month % 3]!;
  const label = `Q${Math.floor(month / 3) + 1} ${new Date().getFullYear()}`;
  await expect(register(page).getByText(label, { exact: true })).toBeVisible();
  await expect(rows(page)).toHaveCount(count);
  await expect(stat(page, 'transactions').getByText(String(count), { exact: true })).toBeVisible();
  await expect(stat(page, 'transactions').getByText(label, { exact: true })).toBeVisible();
});

test('an account opens in all time, and leaving it lands on this month', async ({ page }) => {
  await page.goto('/');
  // Transport has a history but nothing in the current month.
  await openAccount(page, 'Transport');
  const period = register(page).getByRole('combobox', { name: 'period' });
  await expect(period).toHaveValue('all_time');
  await expect(rows(page)).toHaveCount(7);
  await expect(stat(page, 'transactions').getByText('7', { exact: true })).toBeVisible();
  await expect(register(page).getByRole('button', { name: 'previous period' })).toHaveCount(0);

  await period.selectOption('monthly');
  await expect(register(page).getByText(monthLabel(0), { exact: true })).toBeVisible();
  await expect(rows(page)).toHaveCount(0);
  await expect(register(page).getByText('// no transactions in this period')).toBeVisible();
  await expect(stat(page, 'transactions').getByText('0', { exact: true })).toBeVisible();
});

test('internal movement shows only on a scope that holds both sides', async ({ page }) => {
  await page.goto('/');
  // On Checking alone, a transfer to Savings leaves the scope as outflow.
  await openAccount(page, 'Checking');
  await expect(stat(page, 'inflow').getByText('A$47,100.00', { exact: true })).toBeVisible();
  await expect(stat(page, 'outflow').getByText('A$21,229.50', { exact: true })).toBeVisible();
  await expect(dashboard(page).getByText('internal', { exact: true })).toHaveCount(0);

  // Assets rolls up both accounts: five transfers of 1,000 and one of 1,200.
  await openAccount(page, 'Assets');
  await expect(stat(page, 'internal').getByText('A$6,200.00', { exact: true })).toBeVisible();
});
