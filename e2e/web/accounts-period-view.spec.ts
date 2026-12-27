/**
 * The period control in the register header drives the register's window. The
 * counts come from `crates/bc-seed/src/fixture.rs`, which dates its rows by
 * month offset, so they hold on any day.
 */
import type { Page } from '@playwright/test';

import { rows } from './support/accounts.js';
import { expect, test } from './support/app.js';
import { openAccount } from './support/nav.js';
import { granularity, monthLabel, periodButton } from './support/period.js';
import { register } from './support/query.js';

/** Asserts that the register names the window `label` and holds `count` rows. */
async function expectWindow(page: Page, label: string, count: number): Promise<void> {
  await expect(register(page).getByText(label, { exact: true })).toBeVisible();
  await expect(rows(page)).toHaveCount(count);
}

test('stepping the period moves the register', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  await granularity(page).selectOption('monthly');
  await expectWindow(page, monthLabel(0), 4);

  await periodButton(page, 'previous').click();
  await expectWindow(page, monthLabel(1), 7);

  await periodButton(page, 'next').click();
  await expectWindow(page, monthLabel(0), 4);
});

test('a coarser period widens the register', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  await granularity(page).selectOption('monthly');
  await expect(rows(page)).toHaveCount(4);

  await granularity(page).selectOption('quarterly');

  // The quarter so far holds this month and the zero to two months before it.
  const month = new Date().getMonth();
  const label = `Q${Math.floor(month / 3) + 1} ${new Date().getFullYear()}`;
  await expectWindow(page, label, [4, 4 + 7, 4 + 7 + 8][month % 3]!);
});

test('an account opens in all time, and leaving it lands on this month', async ({ page }) => {
  await page.goto('/');
  // Transport has a history but nothing in the current month.
  await openAccount(page, 'Transport');
  await expect(granularity(page)).toHaveValue('all_time');
  await expect(rows(page)).toHaveCount(7);
  await expect(periodButton(page, 'previous')).toHaveCount(0);

  await granularity(page).selectOption('monthly');
  await expectWindow(page, monthLabel(0), 0);
  await expect(register(page).getByText('// no transactions in this period')).toBeVisible();
});
