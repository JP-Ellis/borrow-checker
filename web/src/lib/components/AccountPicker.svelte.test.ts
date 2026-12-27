import { expect, onTestFinished, test, vi } from 'vitest';
import { userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type { AccountRef } from '#lib/api/generated/contract.ts';
import AccountPicker from './AccountPicker.svelte';

const BANK = { id: 'a1', name: 'Assets :: Bank' };
const SAVINGS = { id: 'a2', name: 'Assets :: Bank :: Savings' };
const FOOD = { id: 'e1', name: 'Expenses :: Food' };

/** The picker in a form that remembers what it is told. */
async function picker(chosen: AccountRef | null, accounts = [SAVINGS, BANK, FOOD]) {
  const form = $state({ account: chosen, text: chosen?.name ?? '' });
  const onpick = vi.fn((account: AccountRef) => {
    form.account = account;
  });
  const screen = await render(AccountPicker, {
    accounts,
    get account() {
      return form.account;
    },
    get text() {
      return form.text;
    },
    set text(text) {
      form.text = text;
    },
    onpick,
  });
  const onEscape = vi.fn();
  const listen = (event: KeyboardEvent) => event.key === 'Escape' && onEscape();
  document.body.addEventListener('keydown', listen);
  onTestFinished(() => document.body.removeEventListener('keydown', listen));
  return {
    form,
    onpick,
    onEscape,
    input: screen.getByTestId('account-input'),
    options: screen.getByRole('option'),
    highlighted: screen.getByRole('option', { selected: true }),
    noMatch: screen.getByText('// no account matches —', { exact: false }),
    link: screen.getByRole('link', { name: 'manage accounts ↗' }),
  };
}

test('the arrow keys stop at both ends and Enter picks the highlighted account', async () => {
  const { input, options, highlighted, onpick, form } = await picker(null);
  await input.fill('assets');
  await expect.element(options).toHaveLength(2);
  await expect.element(highlighted).toHaveTextContent(SAVINGS.name);

  await userEvent.keyboard('{ArrowUp}{ArrowDown}{ArrowDown}{ArrowDown}');
  await expect.element(highlighted).toHaveTextContent(BANK.name);
  await userEvent.keyboard('{Enter}');

  expect(onpick.mock.calls).toEqual([[BANK]]);
  expect(form.text).toBe(BANK.name);
  await expect.element(options).not.toBeInTheDocument();
});

test('a press picks an account', async () => {
  const { input, options, onpick } = await picker(BANK);
  await input.fill('food');
  await options.click();
  expect(onpick.mock.calls).toEqual([[FOOD]]);
  await expect.element(input).toHaveValue(FOOD.name);
  await expect.element(options).not.toBeInTheDocument();
});

test('a menu that opens under the pointer keeps its first account highlighted', async () => {
  const { input, options, highlighted } = await picker(null);
  await input.click();
  await options.nth(2).hover();
  await expect.element(highlighted).toHaveTextContent(FOOD.name);
  await userEvent.keyboard('{Escape}');
  await userEvent.type(input, 'e');
  await expect.element(highlighted).toHaveTextContent(SAVINGS.name);
});

test('Enter on a box that holds an account keeps that account', async () => {
  const { input, form } = await picker(BANK);
  await input.click();
  await userEvent.keyboard('{Enter}{ArrowDown}{Enter}');
  expect(form).toEqual({ account: BANK, text: BANK.name });
});

test('Escape closes the menu and restores the account, then reaches the form', async () => {
  const { input, noMatch, onEscape } = await picker(BANK);
  await input.fill('zzz');
  await expect.element(noMatch).toBeVisible();

  await userEvent.keyboard('{Escape}');
  await expect.element(noMatch).not.toBeInTheDocument();
  await expect.element(input).toHaveValue(BANK.name);
  expect(onEscape).not.toHaveBeenCalled();

  await userEvent.keyboard('{Escape}');
  expect(onEscape).toHaveBeenCalledOnce();
});

test('leaving the box closes the menu and keeps the text and the account', async () => {
  const { input, noMatch, form } = await picker(BANK);
  await input.fill('zzz');
  await expect.element(noMatch).toBeVisible();
  await userEvent.tab();
  await expect.element(noMatch).not.toBeInTheDocument();
  expect(form).toEqual({ account: BANK, text: 'zzz' });
});

test('a press on the menu beside its link keeps it open and the box focused', async () => {
  const { input, noMatch, link } = await picker(null);
  await input.fill('zzz');
  await noMatch.click({ position: { x: 4, y: 4 } });
  await expect.element(input).toHaveFocus();
  await expect.element(link).toHaveAttribute('href', '/settings?section=accounts');
  await expect.element(link).toHaveAttribute('target', '_blank');
});

test('Tab leaves a menu long enough to scroll', async () => {
  const many = Array.from({ length: 40 }, (_, i) => ({ id: `${i}`, name: `Account ${i}` }));
  const { input, options } = await picker(null, many);
  const next = document.body.appendChild(document.createElement('button'));
  await input.click();
  await expect.element(options.first()).toBeVisible();
  await userEvent.tab();
  expect(document.activeElement).toBe(next);
  await expect.element(options).not.toBeInTheDocument();
  next.remove();
});

test('a menu follows the accounts as they load', async () => {
  const accounts = $state<AccountRef[]>([]);
  const { input, noMatch, options } = await picker(null, accounts);
  await input.click();
  await expect.element(noMatch).toBeVisible();
  accounts.push(FOOD);
  await expect.element(options).toHaveTextContent(FOOD.name);
});
