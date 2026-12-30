import { afterEach, expect, test, vi } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import Activate from './Activate.svelte';

afterEach(() => vi.unstubAllGlobals());

const LAPTOP = { host: 'laptop', address: '192.0.2.5' };
const UNKNOWN = { kind: 'not_found', detail: 'no computer is waiting under this code' };
const NO_SIGN_IN = { kind: 'not_found', detail: 'this server has no sign-in' };

const field = page.getByRole('textbox', { name: 'Code' });
const submit = page.getByRole('button', { name: 'Continue' });
const approve = page.getByRole('button', { name: 'Approve' });
const deny = page.getByRole('button', { name: 'Deny' });

/** The page over a server that answers each request with `reply`. */
async function activate(reply: (path: string, method: string) => Response | Promise<Response>) {
  const sent: { path: string; method: string; body: unknown }[] = [];
  vi.stubGlobal('fetch', async (path: string, init: RequestInit) => {
    const method = init.method ?? 'GET';
    sent.push({ path, method, body: init.body && JSON.parse(init.body as string) });
    return reply(path, method);
  });
  await render(Activate);
  return sent;
}

async function enter(code: string) {
  await field.fill(code);
  await submit.click();
}

/** The computer `laptop` waits, and every answer about it is taken. */
const waiting = (_path: string, method: string) =>
  method === 'GET' ? Response.json(LAPTOP) : new Response(null, { status: 204 });

test.each([
  { button: approve, approved: true, outcome: 'laptop is signed in. You can close this page.' },
  { button: deny, approved: false, outcome: 'laptop was not signed in. You can close this page.' },
])('a code shows its computer, and $outcome', async ({ button, approved, outcome }) => {
  const sent = await activate(waiting);
  await enter(' wdjb mj-ht ');

  await expect.element(page.getByText('laptop', { exact: true })).toBeVisible();
  await expect.element(page.getByText('192.0.2.5')).toBeVisible();
  await expect
    .element(page.getByText('Approve only a computer you are signing in now.'))
    .toBeVisible();
  expect(sent).toEqual([{ path: '/auth/device/WDJBMJHT', method: 'GET', body: undefined }]);

  await button.click();
  await expect.element(page.getByRole('status')).toHaveTextContent(outcome);
  expect(sent[1]).toEqual({
    path: '/auth/device/WDJBMJHT',
    method: 'POST',
    body: { approve: approved },
  });
});

test.each([
  {
    name: 'an unknown code',
    status: 404,
    body: UNKNOWN,
    text: 'No computer is waiting with that code.',
  },
  {
    name: 'too many wrong codes',
    status: 429,
    body: { kind: 'validation', detail: 'too many wrong codes; try again in 10 minutes' },
    text: 'Too many wrong codes; try again in 10 minutes.',
  },
  {
    name: 'a server without sign-in',
    status: 404,
    body: NO_SIGN_IN,
    text: 'This server has no sign-in.',
  },
])('$name is explained and the code is kept', async ({ status, body, text }) => {
  await activate((path) => {
    if (path !== '/auth/me') return Response.json(body, { status });
    return Response.json({ enabled: body !== NO_SIGN_IN, user: null });
  });
  await enter('wdjb-mjht');

  await expect.element(page.getByRole('alert')).toHaveTextContent(text);
  await expect.element(field).toHaveValue('wdjb-mjht');
});

test('a signed-out visitor gets a link to sign in and come back', async () => {
  await activate(() => new Response('', { status: 401 }));
  await enter('WDJB-MJHT');

  await expect
    .element(page.getByRole('link', { name: 'Sign in' }))
    .toHaveAttribute('href', '/auth/login?return=%2Factivate');
});

test.each(['Approve', 'Deny'])('a double press on %s sends one answer', async (name) => {
  const held = Promise.withResolvers<Response>();
  const sent = await activate((_path, method) =>
    method === 'GET' ? Response.json(LAPTOP) : held.promise,
  );
  await enter('WDJB-MJHT');
  const button = page.getByRole('button', { name });
  await expect.element(button).toBeVisible();

  const element = button.element() as HTMLButtonElement;
  element.click();
  element.click();
  await userEvent.keyboard('{Enter}');

  await expect.element(approve).toBeDisabled();
  await expect.element(deny).toBeDisabled();
  expect(sent.filter(({ method }) => method === 'POST')).toHaveLength(1);
});

test('an approval that got no answer is reported as possibly made', async () => {
  const sent = await activate((_path, method) => {
    if (method === 'GET') return Response.json(LAPTOP);
    throw new TypeError('Failed to fetch');
  });
  await enter('WDJB-MJHT');
  await approve.click();

  await expect
    .element(page.getByText(/^No answer came, so laptop may have been approved: /))
    .toBeVisible();
  expect(sent).toHaveLength(2);
});

test('a computer name is shown as text', async () => {
  const host = '<img src=x onerror=alert(1)>';
  await activate(() => Response.json({ ...LAPTOP, host }));
  await enter('WDJB-MJHT');

  await expect.element(page.getByText(host)).toBeVisible();
});
