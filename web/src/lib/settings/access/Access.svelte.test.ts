import '../../../app.scss';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { page } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type { TokenInfo } from '#lib/api/generated/contract.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { token } from '#lib/testing/access.ts';
import Harness from '#lib/testing/Harness.svelte';
import AccessSection from './AccessSection.svelte';

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'] });
  vi.setSystemTime(new Date(2026, 11, 30, 12));
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const TOKENS = [
  token('login', 'laptop', { last_used_at: '2026-12-30T01:00:00Z' }),
  token('login', 'old-desktop', { expires_at: '2026-12-01T12:00:00Z' }),
  token('machine', 'media-backup', { expires_at: '2027-12-30T12:00:00Z' }),
  token('machine', 'reports'),
  token('machine', 'old-nas', { expires_at: '2026-12-01T12:00:00Z' }),
];
const SECRET = 'not-a-real-secret-0000';

type Reply = () => Response | Promise<Response>;

const noContent: Reply = () => new Response(null, { status: 204 });
const lost: Reply = () => {
  throw new TypeError('Failed to fetch');
};
const refused =
  (status: number, kind: string, detail: string): Reply =>
  () =>
    Response.json({ kind, detail }, { status });
const created: Reply = () => Response.json({ token: SECRET, info: token('machine', 'scripts') });

/** The section over a server that holds `tokens` and answers writes from `replies`. */
async function section(replies: Record<string, Reply> = {}, tokens: TokenInfo[] = TOKENS) {
  const sent: { route: string; body: unknown }[] = [];
  vi.stubGlobal('fetch', async (path: string, init: RequestInit) => {
    const route = `${init.method ?? 'GET'} ${path}`;
    sent.push({ route, body: init.body && JSON.parse(init.body as string) });
    const reply = replies[route];
    if (reply !== undefined) return reply();
    if (route === 'GET /auth/tokens') return Response.json(tokens);
    throw new Error(`unexpected ${route}`);
  });
  const leave = vi.fn();
  const screen = await render(Harness, {
    provide: () => provideToasts(new ToastStore()),
    component: AccessSection,
    with: { user: 'Sam', leave },
  });
  const writes = () => sent.filter(({ route }) => !route.startsWith('GET '));
  const loads = () => sent.filter(({ route }) => route === 'GET /auth/tokens').length;
  return { screen, writes, loads, leave };
}

const button = (name: string) => page.getByRole('button', { name, exact: true });
const computers = page.getByRole('region', { name: 'Computers' });
const machines = page.getByRole('region', { name: 'Machine tokens' });
const nameField = page.getByRole('textbox', { name: 'Name' });
const expiry = page.getByLabelText('Expires', { exact: true });
const secret = page.getByText(SECRET);

async function makeToken(name = 'scripts') {
  await button('New token').click();
  await nameField.fill(name);
  await button('Create').click();
}

test('computers and machine tokens show under their own headings', async () => {
  await section();

  await expect.element(page.getByText('Signed in as Sam')).toBeVisible();
  await expect.element(computers.getByText('laptop', { exact: true })).toBeVisible();
  await expect.element(computers.getByText('last used today')).toBeVisible();
  await expect.element(machines.getByText('expires 30 Dec 2027')).toBeVisible();
  await expect.element(computers.getByRole('button', { name: 'Revoke laptop' })).toBeVisible();
  await expect.element(computers.getByRole('button', { name: 'Remove old-desktop' })).toBeVisible();
  await expect.element(machines.getByRole('button', { name: 'Revoke media-backup' })).toBeVisible();
  await expect.element(machines.getByRole('button', { name: 'Remove old-nas' })).toBeVisible();
  expect(computers.getByText('media-backup').elements()).toHaveLength(0);
});

test('empty lists say so', async () => {
  await section({}, []);

  await expect
    .element(computers.getByText('No computer has signed in with borrow-checker login.'))
    .toBeVisible();
  await expect.element(machines.getByText('No machine tokens.')).toBeVisible();
});

test('a list that does not load is reported, and does not look empty', async () => {
  await section({ 'GET /auth/tokens': refused(500, 'internal', 'the file is locked') });

  await expect.element(page.getByRole('alert')).toMatchTextContent(/the file is locked/);
  expect(page.getByText('No machine tokens.').elements()).toHaveLength(0);
});

test('a new token is shown once, copied, and gone once closed', async () => {
  const copy = vi.spyOn(navigator.clipboard, 'writeText').mockResolvedValue();
  const { writes, loads } = await section({ 'POST /auth/tokens': created });
  await button('New token').click();
  await nameField.fill('scripts');
  const before = loads();
  await button('Create').click();

  await expect.element(secret).toBeVisible();
  expect(writes()).toEqual([
    {
      route: 'POST /auth/tokens',
      body: { name: 'scripts', expires_at: new Date(2027, 11, 30, 23, 59, 59).toISOString() },
    },
  ]);
  await expect.poll(loads).toBeGreaterThan(before);
  await button('Copy').click();
  await expect.element(page.getByText('Copied.')).toBeVisible();
  expect(copy).toHaveBeenCalledWith(SECRET);

  await button('Done').click();
  await expect.element(secret).not.toBeInTheDocument();
  await expect.element(button('New token')).toHaveFocus();
  await button('New token').click();
  await expect.element(secret).not.toBeInTheDocument();
  expect(JSON.stringify([{ ...localStorage }, { ...sessionStorage }, location.href])).not.toContain(
    SECRET,
  );
});

test('a token that cannot be copied stays selectable', async () => {
  vi.spyOn(navigator.clipboard, 'writeText').mockRejectedValue(new Error('not allowed'));
  await section({ 'POST /auth/tokens': created });
  await makeToken();
  await button('Copy').click();

  await expect
    .element(page.getByRole('alert'))
    .toMatchTextContent('Could not copy. Select the token and copy it by hand.');
  expect(getComputedStyle(secret.element()).userSelect).toBe('all');
});

test('the expiry field starts one year from today', async () => {
  await section();
  await button('New token').click();

  await expect.element(expiry).toHaveValue('2027-12-30');
  await expect.element(nameField).toHaveFocus();
});

test.each(['2026-12-30', '2026-01-01', ''])('the expiry %j is refused', async (date) => {
  const { writes } = await section();
  await button('New token').click();
  await nameField.fill('scripts');
  await expiry.fill(date);
  await button('Create').click();

  await expect.element(expiry).toHaveAttribute('aria-invalid', 'true');
  await expect.element(expiry).toHaveAccessibleDescription('Pick a date after today.');
  expect(writes()).toHaveLength(0);
});

test('a taken name shows the server’s message beside the field', async () => {
  const detail = 'a machine token named "reports" already exists';
  await section({ 'POST /auth/tokens': refused(409, 'conflict', detail) });
  await makeToken('reports');

  await expect.element(nameField).toHaveAttribute('aria-invalid', 'true');
  await expect
    .element(nameField)
    .toHaveAccessibleDescription('A machine token named "reports" already exists.');
  await expect.element(nameField).toHaveValue('reports');
});

test('a lost answer says the token may exist, reloads, and creates no other', async () => {
  const { writes, loads } = await section({ 'POST /auth/tokens': lost });
  await button('New token').click();
  await nameField.fill('scripts');
  const before = loads();
  await button('Create').click();

  await expect
    .element(page.getByRole('alert'))
    .toMatchTextContent(/^No answer came, so the token may have been made\./);
  await expect.poll(loads).toBeGreaterThan(before);
  expect(writes()).toHaveLength(1);
});

test('revoking asks first', async () => {
  const { writes, loads } = await section({ 'DELETE /auth/tokens/id-laptop': noContent });
  await button('Revoke laptop').click();
  await expect.element(button('cancel')).toHaveFocus();
  await button('cancel').click();
  await expect.element(button('Revoke laptop')).toHaveFocus();
  expect(writes()).toHaveLength(0);

  await button('Revoke laptop').click();
  const before = loads();
  await button('confirm revoke').click();
  await expect.poll(loads).toBeGreaterThan(before);
  expect(writes()).toHaveLength(1);
});

test('revoking a token that is already gone reloads the list without a failure', async () => {
  const gone = refused(404, 'not_found', 'you have no token with this ID');
  const { loads } = await section({ 'DELETE /auth/tokens/id-old-nas': gone });
  await button('Remove old-nas').click();
  const before = loads();
  await button('confirm remove').click();

  await expect.poll(loads).toBeGreaterThan(before);
  expect(page.getByRole('alert').elements()).toHaveLength(0);
});

test.each([
  { name: 'no answer', reply: lost, text: /so laptop may have been revoked\./, reloads: 1 },
  {
    name: 'a refusal',
    reply: refused(429, 'validation', 'too many requests'),
    text: /laptop was not revoked: .*too many requests/,
    reloads: 0,
  },
])('a revocation met by $name is reported', async ({ reply, text, reloads }) => {
  const { loads } = await section({ 'DELETE /auth/tokens/id-laptop': reply });
  await button('Revoke laptop').click();
  const before = loads();
  await button('confirm revoke').click();

  await expect.element(page.getByRole('alert')).toMatchTextContent(text);
  await expect.element(button('Revoke laptop')).toBeEnabled();
  await expect.poll(loads).toBe(before + reloads);
});

test('sign out everywhere asks first, and cancelling sends nothing', async () => {
  const { writes } = await section();
  await expect.element(button('Revoke laptop')).toBeVisible();
  await button('Sign out everywhere').click();

  await expect.element(page.getByText(/2 machine tokens will stop working/)).toBeVisible();
  await button('cancel').click();
  await expect.element(button('Sign out everywhere')).toHaveFocus();
  expect(writes()).toHaveLength(0);
});

const SIGN_OUTS = [
  { route: 'POST /auth/logout', presses: ['Sign out'] },
  {
    route: 'POST /auth/everywhere',
    presses: ['Sign out everywhere', 'confirm sign out everywhere'],
  },
];

test.each(SIGN_OUTS)('$route leaves once the server answers', async ({ route, presses }) => {
  const held = Promise.withResolvers<Response>();
  const { writes, leave } = await section({ [route]: () => held.promise });
  for (const name of presses) await button(name).click();

  await expect.poll(writes).toHaveLength(1);
  expect(leave).not.toHaveBeenCalled();
  held.resolve(new Response(null, { status: 204 }));
  await expect.poll(() => leave.mock.calls).toEqual([['/auth/signed-out']]);
});

test.each(SIGN_OUTS)('$route that goes unanswered stays and says so', async (row) => {
  const { leave } = await section({ [row.route]: lost });
  for (const name of row.presses) await button(name).click();

  await expect.element(page.getByRole('alert')).toMatchTextContent(/^No answer came, so/);
  expect(leave).not.toHaveBeenCalled();
});

test.each([
  { ...SIGN_OUTS[0], text: /^This browser’s sign-in has already ended\.$/ },
  {
    ...SIGN_OUTS[1],
    text: /^Your sign-in has ended, so other computers and tokens may still work\. Sign in again to check\.$/,
  },
])('$route that finds no sign-in stays and says what that means', async (row) => {
  const { leave } = await section({ [row.route ?? '']: () => new Response('', { status: 401 }) });
  for (const name of row.presses ?? []) await button(name).click();

  await expect.element(page.getByRole('alert')).toMatchTextContent(row.text);
  expect(leave).not.toHaveBeenCalled();
});

test('a page restored by the Back button can sign out again', async () => {
  const { writes } = await section({ 'POST /auth/logout': noContent });
  await button('Sign out').click();
  await expect.element(button('Sign out')).toBeDisabled();

  window.dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }));

  await expect.element(button('Sign out')).toBeEnabled();
  expect(writes()).toHaveLength(1);
});

test('leaving the page drops the secret', async () => {
  await section({ 'POST /auth/tokens': created });
  await makeToken();
  await expect.element(secret).toBeVisible();

  window.dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true }));

  await expect.element(secret).not.toBeInTheDocument();
});

test.each([
  {
    name: 'a 401',
    reply: () => new Response('', { status: 401 }),
    next: /your sign-in has expired/,
  },
  {
    name: 'a 429',
    reply: refused(429, 'validation', 'too many requests'),
    next: /too many requests/,
  },
  {
    name: 'a taken name',
    reply: refused(409, 'conflict', 'a machine token named "scripts" already exists'),
    next: /already exists/,
  },
])('the warning of a lost answer stays beside $name', async ({ reply, next }) => {
  const replies: Reply[] = [lost, reply];
  await section({ 'POST /auth/tokens': () => (replies.shift() ?? created)() });
  await makeToken();
  const warning = page.getByText(/so the token may have been made/);
  await expect.element(warning).toBeVisible();
  await button('Create').click();

  await expect.element(page.getByRole('alert').filter({ hasText: next })).toBeVisible();
  await expect.element(warning).toBeVisible();

  await button('Create').click();
  await expect.element(secret).toBeVisible();
  await expect.element(warning).not.toBeInTheDocument();
});

test('a 404 from something else does not count as revoked', async () => {
  await section({
    'DELETE /auth/tokens/id-laptop': () => new Response('no such route', { status: 404 }),
  });
  await button('Revoke laptop').click();
  await button('confirm revoke').click();

  await expect.element(page.getByRole('alert')).toMatchTextContent(/laptop was not revoked/);
  await expect.element(button('Revoke laptop')).toHaveFocus();
});

test('a row whose list does not reload can be pressed again', async () => {
  let loaded = false;
  await section({
    'DELETE /auth/tokens/id-laptop': noContent,
    'GET /auth/tokens': () => {
      if (loaded) return refused(500, 'internal', 'the file is locked')();
      loaded = true;
      return Response.json(TOKENS);
    },
  });
  await button('Revoke laptop').click();
  await button('confirm revoke').click();

  await expect.element(page.getByRole('alert')).toMatchTextContent(/the file is locked/);
  await expect.element(button('Revoke laptop')).toBeEnabled();
});

test('a long name is shown as text and fits a phone', async () => {
  await page.viewport(375, 740);
  const name = `<b>${'x'.repeat(61)}`;
  await section({}, [token('machine', name)]);
  await expect.element(page.getByText(name)).toBeVisible();

  const element = page.getByText(name).element();
  expect(element.scrollWidth).toBeLessThanOrEqual(element.clientWidth);
  expect(element.getBoundingClientRect().right).toBeLessThanOrEqual(375);
});

test('a token made after the section is left is reported', async () => {
  const held = Promise.withResolvers<Response>();
  const stranded = vi.spyOn(ToastStore.prototype, 'pushSticky');
  const { screen, writes } = await section({ 'POST /auth/tokens': () => held.promise });
  await makeToken();
  await expect.poll(writes).toHaveLength(1);

  await screen.unmount();
  held.resolve(await created());

  await expect
    .poll(() => stranded.mock.calls)
    .toEqual([['error', 'The token scripts was made, but its secret was not shown. Revoke it.']]);
});
