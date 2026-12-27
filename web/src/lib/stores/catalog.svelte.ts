import { createContext } from 'svelte';
import { on } from 'svelte/events';
import { call } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';
import { CatalogHandle } from '#lib/wasm.ts';

/** The ledger facts that query text resolves against. */
export interface CatalogStore {
  /** The last catalog that loaded; `null` until one does. */
  readonly snapshot: CatalogHandle | null;
  /** Whether the latest load failed. */
  readonly failed: boolean;
  refresh(): void;
}

export const [useCatalog, provideCatalog] = createContext<CatalogStore>();

/**
 * Loads the catalog now, on `refresh` and whenever the window regains focus.
 * Call it while a component initialises.
 */
export function catalogStore(): CatalogStore {
  const loaded = resource(
    () => 'query_catalog' as const,
    async (command) => {
      try {
        return new CatalogHandle((await call(command)).value);
      } catch (cause) {
        console.warn('the query catalog did not load', cause);
        throw cause;
      }
    },
  );
  const refresh = () => loaded.refetch();
  $effect(() => on(window, 'focus', refresh));
  return {
    get snapshot() {
      return loaded.value ?? null;
    },
    get failed() {
      return loaded.error !== undefined;
    },
    refresh,
  };
}
