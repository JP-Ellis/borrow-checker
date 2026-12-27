import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { render } from 'vitest-browser-svelte';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import Harness from '#lib/testing/Harness.svelte';
import ToastHost from './ToastHost.svelte';

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

async function host() {
  const toasts = new ToastStore();
  const screen = await render(Harness, {
    provide: () => provideToasts(toasts),
    component: ToastHost,
    with: {},
  });
  return { toasts, status: screen.getByRole('status') };
}

test('a toast leaves after seven seconds and a sticky one stays', async () => {
  const { toasts, status } = await host();
  toasts.push('info', 'passing');
  toasts.pushSticky('warn', 'sticky');

  vi.advanceTimersByTime(6_999);
  await expect.element(status.getByText('passing')).toBeVisible();

  vi.advanceTimersByTime(1);
  await expect.element(status.getByText('passing')).not.toBeInTheDocument();
  vi.advanceTimersByTime(60_000);
  await expect.element(status.getByText('sticky')).toBeVisible();

  await status.getByRole('button', { name: 'dismiss notification' }).click();
  await expect.element(status.getByText('sticky')).not.toBeInTheDocument();
});

test('an action runs once and dismisses only its own toast', async () => {
  const { toasts, status } = await host();
  const onActivate = vi.fn();
  toasts.pushSticky('info', 'other');
  toasts.pushSticky('info', 'restored', { label: 'Clear', onActivate });

  await status.getByRole('button', { name: 'Clear' }).click();

  await expect.element(status.getByText('restored')).not.toBeInTheDocument();
  await expect.element(status.getByText('other')).toBeVisible();
  expect(onActivate).toHaveBeenCalledOnce();
});
