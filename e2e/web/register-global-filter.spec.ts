/**
 * The register narrows to the transactions the global filter matches. The
 * seed's CreditCard account holds 69 transactions.
 */
import { removeChip, rows } from './support/accounts.js';
import { expect, test } from './support/app.js';
import { openAccount } from './support/nav.js';
import { chipLabels, commitStatusToken, commitTagToken } from './support/query.js';

test.beforeEach(async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'CreditCard');
  await expect(rows(page)).toHaveCount(69);
});

test('a tag filter keeps only the tagged rows, and its chip undoes it', async ({ page }) => {
  await commitTagToken(page, 'recurring');
  await expect(chipLabels(page)).toHaveText(['tag:recurring']);
  await expect(rows(page)).toHaveCount(3);
  await expect(rows(page)).toContainText(['Subscription Refund', 'Gym Membership', 'Netflix']);

  await removeChip(page, 'tag:recurring');
  await expect(rows(page)).toHaveCount(69);
  await expect(page.getByTestId('filter-chips')).toBeHidden();
});

test('a balance status splits the register in two', async ({ page }) => {
  // One side of an unmerged transfer is the account's only unbalanced row.
  const oneSided = rows(page).filter({ hasText: 'PAYMENT RECEIVED' });

  await commitStatusToken(page, 'unbalanced');
  await expect(chipLabels(page)).toHaveText(['status:unbalanced']);
  await expect(rows(page)).toHaveCount(1);
  await expect(oneSided).toContainText('unbalanced');

  // A commit ANDs onto the query, so the first status goes before the second.
  await removeChip(page, 'status:unbalanced');
  await commitStatusToken(page, 'balanced');
  await expect(chipLabels(page)).toHaveText(['status:balanced']);
  await expect(rows(page)).toHaveCount(68);
  await expect(oneSided).toHaveCount(0);

  await removeChip(page, 'status:balanced');
  await expect(rows(page)).toHaveCount(69);
});
