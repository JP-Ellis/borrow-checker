import { expect, test } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { ReportTone } from '#lib/api/generated/contract.ts';
import ReportNote from './ReportNote.svelte';

test.each<[ReportTone, number]>([
  ['warn', 1],
  ['neutral', 0],
])('a %s note has %i marks', async (tone, marks) => {
  const screen = await render(ReportNote, { note: { text: 'Check the dates.', tone } });

  await expect.element(screen.getByText(/Check the dates\./)).toBeVisible();
  const mark = screen.getByRole('img', { name: 'needs attention' });
  expect(mark.elements()).toHaveLength(marks);
});
