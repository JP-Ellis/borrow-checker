import { createRawSnippet } from 'svelte';
import { afterEach, expect, test, vi } from 'vitest';
import { page } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import { call, type SettingsInfo, upload } from '#lib/api/generated/contract.ts';
import Shell from './Shell.svelte';

vi.mock('$app/navigation', () => ({ goto: vi.fn() }));
vi.mock('$app/state', () => ({
  page: { url: new URL('http://localhost/accounts?filter=a%20b') },
}));

afterEach(() => vi.unstubAllGlobals());

const SETTINGS: SettingsInfo = {
  financial_year_start_month: 7,
  financial_year_start_day: 1,
  fortnightly_anchor: null,
  display_commodity: 'AUD',
  db_path: 'borrow-checker.db',
  plugin_paths: [],
  config_file_path: null,
};

const banner = page.getByText(/Your sign-in has expired\./);
const link = page.getByRole('link', { name: 'Sign in' });
const note = page.getByRole('textbox', { name: 'note' });

/** The shell over a server whose sign-in the test can end and restore. */
async function shell({ enabled }: { enabled: boolean }) {
  const server = { expired: false };
  vi.stubGlobal('fetch', async (path: string) => {
    if (server.expired) return new Response('', { status: 401 });
    if (path === '/auth/me') return Response.json({ enabled, user: enabled ? 'Sam' : null });
    return Response.json({ value: [], warnings: [] });
  });
  await render(Shell, {
    settings: SETTINGS,
    children: createRawSnippet(() => ({ render: () => '<input aria-label="note" />' })),
  });
  return server;
}

test.each([
  { name: 'a command', send: () => call('list_accounts') },
  { name: 'an upload', send: () => upload('everyday', new File(['x'], 'a.csv')) },
])('$name refused for an expired sign-in shows the banner', async ({ send }) => {
  const server = await shell({ enabled: true });
  await note.fill('unsaved');
  await expect.element(banner).not.toBeInTheDocument();

  server.expired = true;
  await expect(send()).rejects.toThrow();

  await expect
    .element(page.getByRole('alert'))
    .toHaveTextContent('Your sign-in has expired. Sign in');
  await expect
    .element(link)
    .toHaveAttribute('href', '/auth/login?return=%2Faccounts%3Ffilter%3Da%2520b');
  await expect.element(link).toHaveAttribute('target', '_blank');
  await expect.element(note).toHaveValue('unsaved');

  server.expired = false;
  await call('list_accounts');
  await expect.element(banner).not.toBeInTheDocument();
  await expect.element(note).toHaveValue('unsaved');
});

test('a page first served without a session shows the banner', async () => {
  vi.stubGlobal('fetch', async () => new Response('', { status: 401 }));
  await render(Shell, {
    settings: SETTINGS,
    children: createRawSnippet(() => ({ render: () => '<p></p>' })),
  });

  await expect.element(banner).toBeVisible();
});

test('a server without sign-in shows no banner on a 401', async () => {
  const server = await shell({ enabled: false });
  server.expired = true;
  await expect(call('list_accounts')).rejects.toMatchObject({ error: { kind: 'signed_out' } });

  await expect.element(banner).not.toBeInTheDocument();
});
