import type { BudgetWrite, WritePlace } from '#lib/budget/write.svelte.ts';

/** A write helper that sends nothing, for QA pages. It shows `failure` at `place`. */
export function idleWrite(
  place: WritePlace = 'form',
  failure?: string,
  running: WritePlace | null = null,
): BudgetWrite {
  return {
    running,
    errorAt: (at) => (at === place ? failure : undefined),
    run: async () => {},
    clear: () => {},
  };
}
