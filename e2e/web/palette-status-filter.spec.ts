/** Status terms: each commits as its own chip, and an exact label beats a longer match. */
import { expect, test } from './support/app.js';
import { chipLabels, commitStatusToken } from './support/query.js';

test('each status commits as its own chip, joined by and', async ({ page }) => {
  await page.goto('/');
  await commitStatusToken(page, 'unreconciled');
  await commitStatusToken(page, 'unbalanced');
  await expect(chipLabels(page)).toHaveText(['status:unreconciled', 'status:unbalanced']);

  // `balanced` is a substring of `unbalanced`, which is already a chip.
  await commitStatusToken(page, 'balanced');
  await expect(chipLabels(page)).toHaveText(['status:unreconciled', 'status:unbalanced', 'status:balanced']);

  await page.getByRole('button', { name: 'remove status:unbalanced filter' }).click();
  await expect(chipLabels(page)).toHaveText(['status:unreconciled', 'status:balanced']);
});
