import '../../app.scss';
import { createRawSnippet, mount } from 'svelte';
import { expect, test } from 'vitest';
import { render } from 'vitest-browser-svelte';
import StatCard from './StatCard.svelte';
import StatCards from './StatCards.svelte';

/** How many cards each row holds, top to bottom. */
function rows(container: HTMLElement): number[] {
  const tops = [...container.querySelectorAll('.card')].map((c) => c.getBoundingClientRect().top);
  return [...new Set(tops)].map((top) => tops.filter((t) => t === top).length);
}

test.each([
  [5, 1000, [5]],
  [5, 700, [3, 2]],
  [5, 400, [1, 1, 1, 1, 1]],
  [4, 520, [2, 2]],
  [3, 200, [1, 1, 1]],
])('%i cards in %ipx wrap as %j', async (count, width, expected) => {
  const cards = createRawSnippet(() => ({
    render: () => '<div style="display: contents"></div>',
    setup: (target) => {
      for (let i = 0; i < count; i += 1) {
        mount(StatCard, { target, props: { label: `card ${i}`, value: '1' } });
      }
    },
  }));
  const { container } = await render(StatCards, { count, children: cards });
  container.style.width = `${width}px`;

  await expect.poll(() => rows(container)).toEqual(expected);
});
