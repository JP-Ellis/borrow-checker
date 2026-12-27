/** Getting around the loaded app through its own navigation. */
import { expect, type Locator, type Page } from '@playwright/test';

/** The current URL's search parameters. */
export function searchParams(page: Page): URLSearchParams {
  return new URL(page.url()).searchParams;
}

/**
 * Opens Accounts → `name` through the top bar and the sidebar, from any page
 * of the loaded app. The account opens in the window the URL already carries,
 * which is all time on a freshly loaded app. `parents` names the closed branches
 * above it, outermost first.
 *
 * The router writes the address bar only once the new route has rendered, so
 * each step waits for the exact path it expects. The last wait also catches a
 * click that a re-render steered onto a neighbouring row.
 */
export async function openAccount(page: Page, name: string, parents: readonly string[] = []): Promise<void> {
  const at = (path: string) => (url: URL) => url.pathname === path;

  await page.getByTestId('nav-accounts').click();
  await expect(page).toHaveURL(at('/accounts'));

  const tree = page.getByRole('navigation', { name: 'account navigation' }).first();
  await expandBranches(tree, parents);
  const link = tree
    .getByRole('link')
    .filter({ has: page.getByText(name, { exact: true }) });
  const href = await link.getAttribute('href');
  if (href === null) throw new Error(`the sidebar row for ${name} has no link`);
  await link.click();
  await expect(page).toHaveURL(at(new URL(href, page.url()).pathname));

  await expect(page.getByLabel('transaction register')).toBeVisible();
}

/** `openAccount` on a screen too narrow for the tree, which then lives in a drawer. */
export async function openAccountInDrawer(page: Page, name: string, parents: readonly string[] = []): Promise<void> {
  await page.getByTestId('nav-accounts').click();
  await page.getByRole('button', { name: 'Open account navigation' }).click();
  const drawer = page.locator('#bc-sidebar-drawer');
  await expandBranches(drawer, parents);
  await drawer.getByText(name, { exact: true }).click();
  await expect(page.getByTestId('account-path')).toHaveAttribute('title', new RegExp(`(^| :: )${name}$`));
}

/** Opens each closed branch of `tree` that `names` lists. */
async function expandBranches(tree: Locator, names: readonly string[]): Promise<void> {
  for (const name of names) {
    const toggle = tree.getByRole('button', { name: `toggle ${name}`, exact: true });
    if ((await toggle.getAttribute('aria-expanded')) !== 'true') await toggle.click();
  }
}

/** Navigates in-app to `path` through a temporary link, which either UI's router follows. */
export async function routeTo(page: Page, path: string): Promise<void> {
  await page.evaluate((to) => {
    const link = document.createElement('a');
    link.href = to;
    document.body.append(link);
    link.click();
    link.remove();
  }, path);
}
