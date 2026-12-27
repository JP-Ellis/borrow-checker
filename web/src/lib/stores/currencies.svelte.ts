import { createContext } from 'svelte';
import { type CommodityInfo, call } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';

export interface CurrencyStore {
  /** Empty until loaded, and when the load fails. */
  readonly list: readonly CommodityInfo[];
}

export const [useCurrencies, provideCurrencies] = createContext<CurrencyStore>();

const NONE: readonly CommodityInfo[] = [];

/** Loads the currencies once. Call it while a component initialises. */
export function currencyStore(): CurrencyStore {
  const loaded = resource(
    () => 'list_currencies' as const,
    async (command) => (await call(command)).value,
  );
  return {
    get list() {
      return loaded.value ?? NONE;
    },
  };
}
