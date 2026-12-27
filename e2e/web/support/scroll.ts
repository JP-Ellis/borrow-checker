/** The accounts page's scrolling column. */
import type { Locator, Page } from '@playwright/test';

/** The column that holds the account bar, the dashboard and the register. */
export function mainColumn(page: Page): Locator {
  return page.getByTestId('accounts-main-scroll');
}

export async function scrollTop(page: Page): Promise<number> {
  return mainColumn(page).evaluate((el) => el.scrollTop);
}

/** Waits two frames, so a scroll correction that follows a render has run. */
export async function twoFrames(page: Page): Promise<void> {
  await page.evaluate(() => new Promise<void>((resolve) => {
    requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
  }));
}
