/** The register's period control and the window it writes to the URL. */
import { expect, type Locator, type Page } from '@playwright/test';

import { monthsAgo, register } from './query.js';

/** The register's granularity select. */
export function granularity(page: Page): Locator {
  return register(page).getByRole('combobox', { name: 'period' });
}

export function periodButton(page: Page, name: 'previous' | 'next' | 'latest'): Locator {
  return register(page).getByRole('button', { name: `${name} period` });
}

/** The label of the month `n` months before this one, such as "March 2026". */
export function monthLabel(n: number): string {
  const d = new Date();
  d.setDate(1);
  d.setMonth(d.getMonth() - n);
  return `${d.toLocaleString('en', { month: 'long' })} ${d.getFullYear()}`;
}

/** Asserts that the register and the URL both show the month `n` months ago. */
export async function expectMonth(page: Page, n: number): Promise<void> {
  await expect(granularity(page)).toHaveValue('monthly');
  await expect(register(page).getByText(monthLabel(n), { exact: true })).toBeVisible();
  await expect(page).toHaveURL((url) => url.searchParams.get('start') === `${monthsAgo(n)}-01`);
}

/** Asserts that the register shows all time, which has no window to step. */
export async function expectAllTime(page: Page): Promise<void> {
  await expect(granularity(page)).toHaveValue('all_time');
  await expect(periodButton(page, 'previous')).toHaveCount(0);
  await expect(page).toHaveURL((url) => !url.searchParams.has('period') && !url.searchParams.has('start'));
}

/** Steps from this month back to the month `n` months ago. */
export async function stepBack(page: Page, n: number): Promise<void> {
  for (let month = 1; month <= n; month++) {
    await periodButton(page, 'previous').click();
    await expectMonth(page, month);
  }
}
