/**
 * The account bar and the register across viewport widths: what stays in view,
 * which register columns survive and what holds still on scroll.
 */
import type { Page } from '@playwright/test';

import { expect, test } from './support/app.js';
import { openAccount, openAccountInDrawer } from './support/nav.js';
import { register } from './support/query.js';

let pageErrors: Error[] = [];
test.beforeEach(({ page }) => {
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

// MARK: Account bar

test('the account bar is shown before any scroll', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  await expect(page.getByTestId('account-bar')).toBeVisible();
  await expect(page.getByTestId('account-path')).toContainText('Checking');
});

test('the register holds still after a 200 px scroll', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  const main = page.getByTestId('accounts-main-scroll');
  const row = register(page).locator('[data-tx-id]').first();
  await expect(row).toBeVisible();
  // Chromium's scroll anchoring would absorb an inserted bar into scrollTop.
  await main.evaluate((el) => {
    el.style.overflowAnchor = 'none';
    el.scrollTop = 200;
    el.dispatchEvent(new Event('scroll'));
  });
  const read = () =>
    Promise.all([
      main.evaluate((el) => el.scrollTop),
      row.evaluate((el) => el.getBoundingClientRect().top),
    ]);
  const [scrollBefore, topBefore] = await read();
  expect(scrollBefore).toBeGreaterThan(180);
  await page.waitForTimeout(300);
  const [scrollAfter, topAfter] = await read();
  expect(scrollAfter).toBe(scrollBefore);
  expect(topAfter).toBe(topBefore);
});

test('with no account selected the bar is absent', async ({ page }) => {
  await page.goto('/');
  await page.getByTestId('nav-accounts').click();
  await expect(page.getByText('// select an account from the sidebar')).toBeVisible();
  await expect(page.getByTestId('account-bar')).toBeHidden();
});

test('at 400 px a nested account keeps its leaf name in view', async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 800 });
  await page.goto('/');
  await openAccountInDrawer(page, 'Subscriptions', ['Expenses']);
  const path = page.getByTestId('account-path');
  await expect(path).toHaveAttribute('title', /Subscriptions$/);
  const box = await path.boundingBox();
  expect(box?.height).toBeLessThanOrEqual(40);
  // The leaf's last character renders inside the bar's visible box.
  const leafVisible = await path.evaluate((el) => {
    const range = document.createRange();
    const text = el.firstElementChild!.firstChild!;
    range.setStart(text, text.textContent!.length - 1);
    range.setEnd(text, text.textContent!.length);
    const r = range.getBoundingClientRect();
    const b = el.getBoundingClientRect();
    return r.right <= b.right + 1 && r.left >= b.left - 1;
  });
  expect(leafVisible).toBe(true);
});

// MARK: Register

/** Asserts every visible register row renders a non-empty date, payee and amount. */
async function expectCoreCells(page: Page): Promise<void> {
  const rows = register(page).locator('[data-tx-id]');
  await expect(rows.first()).toBeVisible();
  const widths = await rows.evaluateAll((els) =>
    els.slice(0, 10).map((el) => {
      const w = (sel: string) => el.querySelector(sel)?.getBoundingClientRect().width ?? 0;
      return { date: w('[class*="date"]'), payee: w('[class*="payee_cell"]'), amount: w('[class*="amount"]') };
    }),
  );
  for (const w of widths) {
    expect(w.date).toBeGreaterThan(0);
    expect(w.payee).toBeGreaterThan(0);
    expect(w.amount).toBeGreaterThan(0);
  }
}

for (const width of [400, 820, 1280]) {
  test(`at ${width} px every row shows date, payee and amount`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.goto('/');
    if (width < 480) {
      await openAccountInDrawer(page, 'Checking');
    } else {
      await openAccount(page, 'Checking');
    }
    await expectCoreCells(page);
  });
}

test('at 820 px a tagged row keeps at least 12ch of payee', async ({ page }) => {
  await page.setViewportSize({ width: 820, height: 900 });
  await page.goto('/');
  await openAccount(page, 'Subscriptions', ['Expenses']);
  const row = register(page).locator('[data-tx-id]').filter({ hasText: 'Netflix' }).first();
  await expect(row).toBeVisible();
  const ok = await row.evaluate((el) => {
    const payee = el.querySelector('[class*="payee_cell"] [class*="payee"]') as HTMLElement;
    // Computed min-width resolves `12ch` to pixels in the payee's own font.
    const floor = parseFloat(getComputedStyle(payee).minWidth);
    return floor > 0 && payee.getBoundingClientRect().width >= floor - 0.5;
  });
  expect(ok).toBe(true);
});

test('the +N chip titles every tag of the row', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await openAccount(page, 'Subscriptions', ['Expenses']);
  // Only the seeded Netflix row with two tags renders a `+N` chip.
  const row = register(page)
    .locator('[data-tx-id]')
    .filter({ hasText: 'Netflix' })
    .filter({ has: page.locator('[class*="tag_more"]') });
  await expect(row).toHaveCount(1);
  await expect(row.locator('[class*="tag_more"]')).toHaveAttribute('title', 'recurring, subscription');
});

test('header and row columns line up with the balance column on and off', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await openAccount(page, 'Checking');
  await expect(register(page).locator('[data-tx-id]').first()).toBeVisible();
  const tracks = () =>
    register(page).evaluate((el) => {
      const cols = (n: Element | null) => (n ? getComputedStyle(n).gridTemplateColumns : '');
      return [cols(el.querySelector('[class*="col_headers"]')), cols(el.querySelector('[data-tx-id]'))];
    });
  const [headOn, rowOn] = await tracks();
  expect(headOn).toBe(rowOn);
  // The mode button cycles; click until the register hides the balance track.
  for (let i = 0; i < 4 && (await register(page).getAttribute('data-balance')) !== 'hidden'; i++) {
    await page.getByTestId('balance-mode').click();
  }
  await expect(register(page)).toHaveAttribute('data-balance', 'hidden');
  const [headOff, rowOff] = await tracks();
  expect(headOff).toBe(rowOff);
  expect(headOff).not.toBe(headOn);
});
