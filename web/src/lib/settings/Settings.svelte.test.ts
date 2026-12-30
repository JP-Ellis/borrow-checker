import '../../app.scss';
import { afterEach, expect, test, vi } from 'vitest';
import { page } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import Harness from '#lib/testing/Harness.svelte';
import { SETTINGS } from '#lib/testing/settings.ts';
import Settings from './Settings.svelte';

afterEach(() => vi.unstubAllGlobals());

const access = page.getByRole('button', { name: 'Access' });
const general = page.getByRole('button', { name: 'General' });
const heading = (name: string) => page.getByRole('heading', { name, exact: true });

/** The page as `?section=access` opens it, over a server that answers `me` with `reply`. */
async function settings(reply: Promise<Response>) {
  vi.stubGlobal('fetch', async (path: string) => (path === '/auth/me' ? reply : Response.json([])));
  await render(Harness, {
    provide: () => {
      provideSettings(settingsStore(SETTINGS));
      provideToasts(new ToastStore());
    },
    component: Settings,
    with: { wanted: 'access', backup: null, entry: null, onentered: () => {} },
  });
}

test('the Access section waits for the server to say that it signs people in', async () => {
  const held = Promise.withResolvers<Response>();
  await settings(held.promise);
  await expect.element(general).toBeVisible();
  expect(access.elements()).toHaveLength(0);
  expect(heading('Financial Year').elements()).toHaveLength(0);

  held.resolve(Response.json({ enabled: true, user: 'Sam' }));
  await expect.element(access).toHaveAttribute('aria-current', 'page');
  await expect.element(heading('Access')).toBeVisible();
});

test('without sign-in there is no Access button, and its link opens General', async () => {
  await settings(Promise.resolve(Response.json({ enabled: false, user: null })));

  await expect.element(general).toHaveAttribute('aria-current', 'page');
  await expect.element(heading('Financial Year')).toBeVisible();
  expect(access.elements()).toHaveLength(0);
});

test('a focus asks who is signed in again', async () => {
  let user = 'Sam';
  vi.stubGlobal('fetch', async (path: string) =>
    Response.json(path === '/auth/me' ? { enabled: true, user } : []),
  );
  await render(Harness, {
    provide: () => {
      provideSettings(settingsStore(SETTINGS));
      provideToasts(new ToastStore());
    },
    component: Settings,
    with: { wanted: 'access', backup: null, entry: null, onentered: () => {} },
  });
  await expect.element(page.getByText('Signed in as Sam')).toBeVisible();

  user = 'Alex';
  window.dispatchEvent(new FocusEvent('focus'));

  await expect.element(page.getByText('Signed in as Alex')).toBeVisible();
});
