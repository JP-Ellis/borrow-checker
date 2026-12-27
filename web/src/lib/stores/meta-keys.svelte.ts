import { createContext } from 'svelte';
import { on } from 'svelte/events';
import { call, type MetaKeyDefDto } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';

export interface MetaKeyStore {
  /**
   * Every registered metadata key. Empty until loaded: an editor shows the
   * value of an unknown key as untyped.
   */
  readonly list: readonly MetaKeyDefDto[];
}

export const [useMetaKeys, provideMetaKeys] = createContext<MetaKeyStore>();

const NONE: readonly MetaKeyDefDto[] = [];

/**
 * Loads the keys now and whenever the window regains focus, when a key the CLI
 * or an import registered first matters. Call it while a component initialises.
 */
export function metaKeyStore(): MetaKeyStore {
  const loaded = resource(
    () => 'list_metadata_keys' as const,
    async (command) => (await call(command)).value,
  );
  $effect(() => on(window, 'focus', () => loaded.refetch()));
  return {
    get list() {
      return loaded.value ?? NONE;
    },
  };
}
