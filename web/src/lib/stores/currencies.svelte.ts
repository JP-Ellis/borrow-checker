import { createContext } from 'svelte';
import { type CommodityInfo, call } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';

export interface CurrencyStore {
  /** Empty until loaded, and when the load fails. */
  readonly list: readonly CommodityInfo[];
  /** Loads the list again. A failure keeps the last one. */
  refresh(): void;
}

export const [useCurrencies, provideCurrencies] = createContext<CurrencyStore>();

const NONE: readonly CommodityInfo[] = [];

/** Loads the currencies now and on `refresh`. Call it while a component initialises. */
export function currencyStore(): CurrencyStore {
  const loaded = resource(
    () => 'list_currencies' as const,
    async (command) => (await call(command)).value,
  );
  return {
    get list() {
      return loaded.value ?? NONE;
    },
    refresh: () => loaded.refetch(),
  };
}
