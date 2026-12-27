/** Measuring the top bar. */
import { expect, type Page } from '@playwright/test';

/**
 * Waits for web fonts and two frames. The fonts load with `display=swap`, so
 * a measurement taken before they land reads the fallback font's widths.
 */
export async function settled(page: Page): Promise<void> {
  await page.evaluate(async () => {
    await document.fonts.ready;
    await new Promise<void>((resolve) =>
      requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
    );
  });
}

/**
 * Asserts that at `width` the top bar fits, and that its tabs and search
 * button are not painted over.
 */
export async function expectTopBarFits(page: Page, width: number): Promise<void> {
  await settled(page);
  const result = await page.getByRole('banner').evaluate((bar) => {
    const visible = (el: Element) => {
      const r = el.getBoundingClientRect();
      return r.width > 0 && r.height > 0;
    };
    const targets = [
      ...bar.querySelectorAll('[data-testid^="nav-"]'),
      ...bar.querySelectorAll('button[aria-label^="open command palette"]'),
    ].filter(visible);
    const covered = targets
      .filter((el) => {
        const r = el.getBoundingClientRect();
        const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
        return !hit || !(hit === el || el.contains(hit));
      })
      .map((el) => el.getAttribute('data-testid') ?? el.getAttribute('aria-label'));
    // scrollWidth misses items that only run into the bar's end padding.
    const contentRight = bar.getBoundingClientRect().right - parseFloat(getComputedStyle(bar).paddingRight);
    const itemsRight = Math.max(...[...bar.querySelectorAll('*')].filter(visible).map((el) => el.getBoundingClientRect().right));
    return {
      scrollWidth: bar.scrollWidth,
      clientWidth: bar.clientWidth,
      itemsRight,
      contentRight,
      covered,
      checked: targets.length,
    };
  });
  expect(result.checked).toBeGreaterThan(3);
  expect(result.scrollWidth).toBeLessThanOrEqual(result.clientWidth);
  expect(result.itemsRight).toBeLessThanOrEqual(result.contentRight);
  expect(result.clientWidth).toBeLessThanOrEqual(width);
  expect(result.covered).toEqual([]);
}
