/**
 * Sidebar balances share one compact style: currency symbol and sign on
 * every figure, three significant figures, rounded. `—` marks an account
 * with nothing posted; a zero sum shows a zero. The sidebar QA page renders
 * each case with the rollup on and off, and both must read the same.
 *
 * Playwright's default `en-US` locale renders AUD as `A$`.
 */
import { expect, test } from '../web/support/app.js';

const FIGURES: [account: string, figure: string][] = [
  ['Petty Cash', '+A$685'],
  ['Term Deposit', '+A$43.2K'],
  ['Coin Jar', '+A$0.42'],
  ['Clearing', 'A$0'],
  ['Unused Saver', '—'],
  ['Home Loan', '−A$1.25M'],
];

for (const panel of ['figures, sub-accounts on', 'figures, sub-accounts off']) {
  test(`sidebar figures read compactly (${panel})`, async ({ page }) => {
    await page.goto('/__test/page/accounts/sidebar');
    const region = page.getByRole('region', { name: panel, exact: true });

    for (const [account, figure] of FIGURES) {
      await expect(region.getByRole('link', { name: account })).toHaveText(
        `${account}${figure}`,
      );
    }
  });
}
