/** Building a filter from the palette's tag and account suggestions. */
import { expect, test } from './support/app.js';
import { accountSuggestions, chipLabels, commitHighlighted, commitTagToken, options, paletteInput } from './support/query.js';

test('a tag search narrows to one tag and commits it as a chip', async ({ page }) => {
  await page.goto('/');
  await commitTagToken(page, 'recurring');
  await expect(chipLabels(page)).toHaveText(['tag:recurring']);
});

test('accounts list by full path and chip by their shortest unique name', async ({ page }) => {
  await page.goto('/');

  const car = await accountSuggestions(page, 'car');
  expect(car).toContain('Assets :: Car');
  expect(car).toContain('Liabilities :: CarLoan');
  // The highlighted run keeps the account's case, not the query's.
  await expect(options(page).locator('mark').first()).toHaveText('Car');
  await paletteInput(page).press('Escape');

  expect(await accountSuggestions(page, 'drinking')).toEqual(['Expenses :: Utilities :: Water :: Drinking']);
  await commitHighlighted(page);
  await expect(chipLabels(page)).toHaveText(['account:Drinking']);
});
