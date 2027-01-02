import { createRawSnippet } from 'svelte';
import { expect, test } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { ReportSection as Section } from '#lib/api/generated/contract.ts';
import ReportSection from './ReportSection.svelte';

const children = createRawSnippet(() => ({ render: () => '<p>the payment</p>' }));
const payment: Section = { title: 'Payment', collapsed: true, blocks: [] };

test('a refresh keeps how the reader folded a section', async () => {
  let section = $state.raw(payment);
  const screen = await render(ReportSection, {
    get section() {
      return section;
    },
    children,
  });
  const body = screen.getByText('the payment');
  const summary = screen.getByText('Payment', { exact: true });
  await expect.element(body).not.toBeVisible();

  await summary.click();
  await expect.element(body).toBeVisible();
  await summary.click();
  await expect.element(body).not.toBeVisible();

  section = { ...payment, title: 'Payments', collapsed: false };
  await expect.element(screen.getByText('Payments')).toBeVisible();
  await expect.element(body).not.toBeVisible();
});

test('a parent can open a folded section, and hears when the reader folds it', async () => {
  let open = $state(false);
  const screen = await render(ReportSection, {
    section: payment,
    children,
    get open() {
      return open;
    },
    set open(value) {
      open = value;
    },
  });
  await expect.element(screen.getByText('the payment')).not.toBeVisible();

  open = true;
  await expect.element(screen.getByText('the payment')).toBeVisible();

  await screen.getByText('Payment', { exact: true }).click();
  await expect.poll(() => open).toBe(false);
});

test('a section without a title cannot be folded', async () => {
  const screen = await render(ReportSection, { section: { ...payment, title: null }, children });
  await expect.element(screen.getByText('the payment')).toBeVisible();
});
