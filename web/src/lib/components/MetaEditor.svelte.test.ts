import '../../app.scss';
import { expect, onTestFinished, test, vi } from 'vitest';
import { userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type {
  CommodityInfo,
  DecimalString,
  MetaEntryDto,
  MetaKeyDefDto,
  MetaValueDto,
} from '#lib/api/generated/contract.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { provideMetaKeys } from '#lib/stores/meta-keys.svelte.ts';
import Harness from '#lib/testing/Harness.svelte';
import MetaEditor from './MetaEditor.svelte';
import { emitRows, type MetaRow, rowsFromEntries } from './meta-rows.ts';

const BANK = { id: 'a1', name: 'Assets :: Bank' };
const FOOD = { id: 'e1', name: 'Expenses :: Food' };
const KEYS: MetaKeyDefDto[] = [
  { key: 'payee', ty: 'text' },
  { key: 'payee-id', ty: 'number' },
  { key: 'cleared', ty: 'date' },
  { key: 'budgeted', ty: 'amount' },
  { key: 'seen-at', ty: 'timestamp' },
  { key: 'offset', ty: 'account' },
];
const AUD: CommodityInfo = {
  id: 'c1',
  code: 'AUD',
  symbol: 'A$',
  aliases: [],
  decimals: 2,
  is_iso: true,
  symbol_after: false,
};

function entry(key: string, value: MetaValueDto, mismatched = false): MetaEntryDto {
  return { key, value, mismatched };
}
const text = (key: string, value: string) => entry(key, { text: value });
const usd = (value: string): MetaValueDto => ({
  amount: { value: value as DecimalString, currency_code: 'USD' },
});

/** The editor in a form that remembers its rows. */
async function editor(...entries: MetaEntryDto[]) {
  const form = $state<{ rows: MetaRow[] }>({ rows: rowsFromEntries(entries) });
  let keys = $state.raw(KEYS);
  const screen = await render(Harness, {
    provide: () => {
      provideCurrencies({ list: [AUD], refresh: () => {} });
      provideMetaKeys({
        get list() {
          return keys;
        },
        add: (key) => {
          keys = [...keys, key];
        },
        refresh: () => {},
      });
    },
    component: MetaEditor,
    with: {
      get rows() {
        return form.rows;
      },
      onchange: (rows: MetaRow[]) => {
        form.rows = rows;
      },
      accounts: [BANK, FOOD],
      defaultCommodity: 'AUD',
    },
  });
  return {
    screen,
    form,
    saved: () => emitRows($state.snapshot(form.rows) as MetaRow[]),
    keys: screen.getByTestId('meta-key'),
    values: screen.getByTestId('meta-value'),
    account: screen.getByTestId('account-input'),
    menu: screen.getByRole('listbox'),
    options: screen.getByRole('listbox').getByRole('option'),
  };
}

test('a new row is keyed, typed and followed by another from the keyboard', async () => {
  const { screen, saved, keys, values, options } = await editor(text('payee', 'Grocer'));
  await screen.getByTestId('meta-add').click();
  await expect.element(keys.nth(1)).toHaveFocus();

  await userEvent.keyboard('E{ArrowDown}{ArrowDown}');
  await expect.element(options.nth(2)).toHaveAttribute('aria-selected', 'true');
  await userEvent.keyboard('{ArrowUp}{Enter}');
  await expect.element(values.nth(1)).toHaveFocus();
  await userEvent.keyboard('7{Enter}');

  await expect.element(keys.nth(2)).toHaveFocus();
  expect(saved()).toEqual([
    text('payee', 'Grocer'),
    entry('payee-id', { number: '7' as DecimalString }),
  ]);
});

test('Enter keeps a key that is registered as typed', async () => {
  const { saved, keys, values, options } = await editor(text('note', 'weekly'));
  await keys.fill('PAYEE');
  await expect.element(keys).toHaveValue('payee');
  await expect.element(options).toHaveTextContent('payee-id number');
  await userEvent.keyboard('{Enter}');
  await expect.element(values).toHaveFocus();
  expect(saved()).toEqual([text('payee', 'weekly')]);
});

test('a new key takes the type chosen in the menu', async () => {
  const { screen, saved, keys, values, menu } = await editor(text('payee', '12'));
  await keys.fill('weight');
  await screen.getByRole('combobox', { name: 'type of the new key' }).selectOptions('number');
  await expect.element(menu).toBeVisible();
  await screen.getByText('+ create key "weight" as').click();
  await expect.element(menu).not.toBeInTheDocument();
  await expect.element(values).toHaveFocus();
  expect(saved()).toEqual([entry('weight', { number: '12' as DecimalString })]);
});

test('a key the server would refuse says why and offers no creation', async () => {
  const { screen, saved, keys, menu } = await editor(text('payee', 'Grocer'));
  await keys.fill('due date');
  await expect
    .element(screen.getByText("only contain letters, digits, '_' and '-'", { exact: false }))
    .toBeVisible();
  await expect.element(menu).not.toBeInTheDocument();
  expect(saved()).toEqual([]);
});

test('Escape closes the key menu before it reaches the form', async () => {
  const { keys, menu } = await editor(text('payee', 'Grocer'));
  const onEscape = vi.fn();
  document.body.addEventListener('keydown', onEscape);
  onTestFinished(() => document.body.removeEventListener('keydown', onEscape));
  await keys.click();
  await expect.element(menu).toBeVisible();

  await userEvent.keyboard('{Escape}');
  await expect.element(menu).not.toBeInTheDocument();
  expect(onEscape).not.toHaveBeenCalled();
  await userEvent.keyboard('{Escape}');
  expect(onEscape).toHaveBeenCalledOnce();
});

test('a press on the key menu beside its options keeps it open, and leaving closes it', async () => {
  const { keys, menu } = await editor(text('payee', 'Grocer'));
  await keys.click();
  await menu.click({ position: { x: 2, y: 2 } });
  await expect.element(keys).toHaveFocus();
  await expect.element(keys).toHaveValue('payee');
  await expect.element(menu).toBeVisible();
  await userEvent.tab();
  await expect.element(menu).not.toBeInTheDocument();
});

test('Backspace removes a row once it is empty, and the row above takes over', async () => {
  const { screen, saved, keys, values } = await editor(text('payee', 'Grocer'));
  await screen.getByTestId('meta-add').click();
  await expect.element(keys.nth(1)).toHaveFocus();
  await userEvent.keyboard('x{Backspace}');
  await expect.element(keys).toHaveLength(2);
  await userEvent.keyboard('{Backspace}');
  await expect.element(values).toHaveFocus();
  expect(saved()).toEqual([text('payee', 'Grocer')]);
});

test('Alt and an arrow move one of two rows that share a key, with its focus', async () => {
  const { saved, values } = await editor(text('payee', 'first'), text('payee', 'second'));
  await values.nth(1).click();
  await userEvent.keyboard('{Alt>}{ArrowUp}{ArrowUp}{/Alt}');
  await expect.element(values.first()).toHaveValue('second');
  await expect.element(values.first()).toHaveFocus();
  expect(saved()).toEqual([text('payee', 'second'), text('payee', 'first')]);
});

test('the × removes its own row', async () => {
  const { screen, saved } = await editor(text('note', 'first'), text('note', 'second'));
  await screen.getByRole('button', { name: 'remove metadata entry' }).first().click();
  expect(saved()).toEqual([text('note', 'second')]);
});

test('an amount shows its own currency and keeps it through an edit', async () => {
  const { screen, saved, values } = await editor(entry('budgeted', usd('42.00')));
  await expect.element(values).toHaveValue('42.00');
  await expect.element(screen.getByRole('option', { name: 'USD' })).toBeInTheDocument();
  await values.fill('43');
  expect(saved()).toEqual([entry('budgeted', usd('43'))]);
});

test('a flagged row stays one text box and says when it will be repaired', async () => {
  const { screen, saved, values } = await editor(entry('budgeted', { text: 'forty' }, true));
  await expect.element(screen.getByText('⚠ not an amount')).toBeVisible();
  await values.fill('forty USD');
  await expect.element(screen.getByText('⚠ not an amount')).toBeVisible();
  await values.fill('40 USD');
  await expect.element(screen.getByText('↺ repairs on save')).toBeVisible();
  expect(screen.container.querySelector('select')).toBeNull();
  expect(saved()).toEqual([text('budgeted', '40 USD')]);
});

test('a timestamp that does not fit says so and is still saved', async () => {
  const { screen, saved, values } = await editor(text('seen-at', 'last week'));
  const warning = screen.getByText('⚠ not a timestamp');
  await expect.element(warning).not.toBeInTheDocument();
  await values.fill('yesterday');
  await expect.element(warning).toBeVisible();
  expect(saved()).toEqual([text('seen-at', 'yesterday')]);
});

test('a deleted account shows its old path until another is picked', async () => {
  const { screen, saved, account, options } = await editor(text('offset', 'Assets :: Old'));
  const old = screen.getByText('⊘ Assets :: Old (deleted)');
  await expect.element(old).toBeVisible();
  await account.fill('food');
  await options.click();
  await expect.element(old).not.toBeInTheDocument();
  await expect.element(account).toHaveValue(FOOD.name);
  expect(saved()).toEqual([entry('offset', { account: FOOD.id })]);
});

test('a discard restores the picker, though only its text had changed', async () => {
  const entries = [entry('offset', { account: BANK.id })];
  const { form, account } = await editor(...entries);
  await account.fill('zzz');
  form.rows = rowsFromEntries(entries);
  await expect.element(account).toHaveValue(BANK.name);
});

test('a key the registry lacks is read-only and an unknown account is named', async () => {
  const { screen, saved, values } = await editor(
    entry('shipment', usd('5')),
    entry('offset', { account: 'gone' }),
  );
  await expect.element(screen.getByText('5 USD')).toBeVisible();
  await expect.element(values).not.toBeInTheDocument();
  await expect.element(screen.getByText('⚠ unknown account gone')).toBeVisible();
  expect(saved()).toEqual([entry('shipment', usd('5')), entry('offset', { account: 'gone' })]);
});
