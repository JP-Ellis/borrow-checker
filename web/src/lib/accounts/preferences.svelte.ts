/** What the accounts page remembers per browser. */
import { untrack } from 'svelte';
import { SvelteSet } from 'svelte/reactivity';
import type { AccountNode } from '#lib/api/generated/contract.ts';
import { local } from '#lib/storage.ts';
import { type BalanceMode, nextMode, parseMode } from './balance-mode.ts';
import { ancestorsOf } from './tree.ts';

/** `localStorage` key holding `1` or `0`. */
const ROLLUP_KEY = 'bc.accounts.rollup';

/** `localStorage` key holding a `BalanceMode`. */
const BALANCE_KEY = 'accounts.balance_mode';

/** `localStorage` key holding the open accounts' ids as a JSON array. */
const EXPANDED_KEY = 'bc.sidebar.expanded';

/**
 * The page's "include sub-accounts" toggle. It starts on: a root account holds
 * no postings of its own and would show nothing.
 */
export class IncludeDescendants {
  #on = $state(local.get(ROLLUP_KEY) !== '0');

  get on(): boolean {
    return this.#on;
  }

  set on(on: boolean) {
    this.#on = on;
    local.set(ROLLUP_KEY, on ? '1' : '0');
  }
}

/** What the register's balance column shows. */
export class BalanceColumn {
  #mode = $state(parseMode(local.get(BALANCE_KEY)));

  get mode(): BalanceMode {
    return this.#mode;
  }

  /** Turns to the next mode. */
  cycle(): void {
    this.#mode = nextMode(this.#mode);
    local.set(BALANCE_KEY, this.#mode);
  }
}

/**
 * The ids of the accounts whose children show. The roots open on a browser's
 * first visit. The accounts above `selected` open whenever it or the list
 * changes. Call it while a component initialises.
 */
export function expandedAccounts(
  nodes: () => readonly AccountNode[] | undefined,
  selected: () => string | undefined,
): SvelteSet<string> {
  // Only an absent entry means a first visit. An empty array is a sidebar the
  // user closed.
  const stored = readExpanded();
  let seeded = stored !== null;
  const expanded = new SvelteSet(stored);

  $effect(() => {
    const list = nodes();
    if (list === undefined) return;
    const id = selected();
    const opened = id === undefined ? [] : ancestorsOf(list, id);
    if (!seeded) {
      opened.push(...list.filter((node) => node.parent_id === null).map((node) => node.id));
      seeded = true;
    }
    untrack(() => {
      for (const account of opened) expanded.add(account);
    });
  });

  $effect(() => {
    const ids = [...expanded].sort();
    // Saved before the list loads, an empty set would read as closed by hand.
    if (seeded) local.set(EXPANDED_KEY, JSON.stringify(ids));
  });

  return expanded;
}

function readExpanded(): string[] | null {
  const raw = local.get(EXPANDED_KEY);
  if (raw === null) return null;
  try {
    const ids: unknown = JSON.parse(raw);
    return Array.isArray(ids) && ids.every((id) => typeof id === 'string') ? ids : null;
  } catch {
    return null;
  }
}
