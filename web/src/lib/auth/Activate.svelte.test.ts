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
const back = page.getByRole('button', { name: 'Use another code' });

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

const lost = () => {
  throw new TypeError('Failed to fetch');
};

test.each([
  { name: 'no answer', reply: lost, opening: 'No answer came' },
  {
    name: 'a failing server',
    reply: () => new Response('boom', { status: 500 }),
    opening: 'The server answered with an error',
  },
])('an approval met by $name is reported as possibly made', async ({ reply, opening }) => {
  const sent = await activate((_path, method) =>
    method === 'GET' ? Response.json(LAPTOP) : reply(),
  );
  await enter('WDJB-MJHT');
  await approve.click();

  const warning = `${opening}, so laptop may have been approved. Check with borrow-checker token list.`;
  await expect.element(page.getByRole('alert')).toBeVisible();
  await expect.element(page.getByText(new RegExp(`^${warning}`))).toBeVisible();
  expect(sent).toHaveLength(2);
});

test.each([
  { name: 'a second Approve', again: () => approve.click() },
  { name: 'Deny', again: () => deny.click() },
  {
    name: 'looking the code up again',
    again: async () => {
      await back.click();
      await submit.click();
    },
  },
])('the warning stays when $name finds no computer', async ({ again }) => {
  let approved = false;
  const sent = await activate((path, method) => {
    if (path === '/auth/me') return Response.json({ enabled: true, user: 'Sam' });
    if (approved) return Response.json(UNKNOWN, { status: 404 });
    if (method === 'GET') return Response.json(LAPTOP);
    approved = true;
    return lost();
  });
  await enter('WDJB-MJHT');
  await approve.click();
  await expect.element(approve).toBeEnabled();
  await again();

  await expect.element(field).toBeVisible();
  await expect
    .element(
      page.getByText(/so laptop may have been approved\. Check with borrow-checker token list\./),
    )
    .toBeVisible();
  expect(sent.length).toBeGreaterThan(2);
});

test.each([
  { status: 401, body: '', next: 'You are signed out.' },
  {
    status: 429,
    body: JSON.stringify({ kind: 'validation', detail: 'too many wrong codes; try again later' }),
    next: 'Too many wrong codes; try again later.',
  },
])('the warning stays beside the message of a $status', async ({ status, body, next }) => {
  let approved = false;
  await activate((_path, method) => {
    if (approved) return new Response(body, { status });
    if (method === 'GET') return Response.json(LAPTOP);
    approved = true;
    return lost();
  });
  await enter('WDJB-MJHT');
  await approve.click();
  await expect.element(approve).toBeEnabled();
  await approve.click();

  await expect.element(page.getByRole('alert').filter({ hasText: next })).toBeVisible();
  await expect.element(page.getByText(/so laptop may have been approved\./)).toBeVisible();
});

test('a lost denial keeps the warning of a lost approval', async () => {
  await activate((_path, method) => (method === 'GET' ? Response.json(LAPTOP) : lost()));
  await enter('WDJB-MJHT');
  await approve.click();
  await expect.element(deny).toBeEnabled();
  await deny.click();

  await expect.element(page.getByText(/so laptop may have been denied\./)).toBeVisible();
  await expect.element(page.getByText(/so laptop may have been approved\./)).toBeVisible();
});

test('the details take the focus, so that no key press approves', async () => {
  const sent = await activate(waiting);
  await field.fill('WDJB-MJHT');
  await userEvent.keyboard('{Enter}');

  await expect
    .element(page.getByRole('group', { name: 'Computer that asks to sign in' }))
    .toHaveFocus();
  await userEvent.keyboard('{Enter}');
  expect(sent).toHaveLength(1);

  await approve.click();
  await expect.element(page.getByRole('status')).toHaveFocus();
});

test('another code can be entered without answering', async () => {
  const sent = await activate(waiting);
  await enter('WDJB-MJHT');
  await back.click();

  await expect.element(field).toHaveFocus();
  await expect.element(field).toHaveValue('WDJB-MJHT');
  expect(sent).toHaveLength(1);
});

test.each([
  { name: 'the outcome', reply: () => new Response(null, { status: 204 }), shown: 'status' },
  { name: 'a lost approval', reply: lost, shown: 'alert' },
] as const)('a long computer name fits a phone in $name', async ({ reply, shown }) => {
  await page.viewport(375, 740);
  const host = 'x'.repeat(64);
  await activate((_path, method) =>
    method === 'GET' ? Response.json({ ...LAPTOP, host }) : reply(),
  );
  await enter('WDJB-MJHT');
  await approve.click();
  await expect.element(page.getByRole(shown)).toBeVisible();

  const element = page.getByRole(shown).element();
  expect(element.scrollWidth).toBeLessThanOrEqual(element.clientWidth);
  expect(element.getBoundingClientRect().right).toBeLessThanOrEqual(375);
});

test('a computer name is shown as text', async () => {
  const host = '<img src=x onerror=alert(1)>';
  await activate(() => Response.json({ ...LAPTOP, host }));
  await enter('WDJB-MJHT');

  await expect.element(page.getByText(host)).toBeVisible();
});
