/** Requests that several pages make, and how a page repeats its own. */
import { on } from 'svelte/events';
import { type AccountNode, call, type Reply, type TagInfo } from '#lib/api/generated/contract.ts';
import { type Resource, resource } from '#lib/resource.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';

/** `value` is `undefined` until the reply for what the page shows now arrives. */
export type Loaded<T> = Pick<Resource<unknown, T>, 'value' | 'error' | 'busy'>;

/** Loads every account. Call it while a component initialises. */
export function allAccounts(): Loaded<AccountNode[]> {
  return current(
    () => ({}),
    () => call('list_accounts'),
  );
}

/** Loads every tag. Call it while a component initialises. */
export function allTags(): Loaded<TagInfo[]> {
  return current(
    () => ({}),
    () => call('list_tags'),
  );
}

/**
 * Loads `run(args())`, and again after a write and when the window regains
 * focus. A reload of the same `args` keeps the last reply on show, even one
 * that fails. Undefined `args` load nothing.
 */
export function current<A, T>(
  args: () => A | undefined,
  run: (args: A) => Promise<Reply<T>>,
): Loaded<T> {
  const { loaded, answers } = latest(args, run);
  return {
    get value() {
      return answers() ? loaded.value : undefined;
    },
    get error() {
      return loaded.error;
    },
    get busy() {
      return loaded.busy;
    },
  };
}

/**
 * Loads as `current` does. `loaded.value` stays while other `args` load and
 * when they fail, and `answers` says whether it answers the present ones.
 */
export function latest<A, T>(
  args: () => A | undefined,
  run: (args: A) => Promise<Reply<T>>,
): { loaded: Resource<{ args: A; writes: number }, T>; answers: () => boolean } {
  const writes = useWriteEpoch();
  const loaded = resource(
    () => {
      const wanted = args();
      return wanted === undefined ? undefined : { args: wanted, writes: writes.value };
    },
    async (key) => (await run(key.args)).value,
  );
  // Another window may have changed the ledger.
  $effect(() => on(window, 'focus', () => loaded.refetch()));
  const answers = $derived(JSON.stringify(loaded.valueKey?.args) === JSON.stringify(args()));
  return { loaded, answers: () => answers };
}
