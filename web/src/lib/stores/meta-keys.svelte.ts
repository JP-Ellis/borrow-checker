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
  /**
   * Lists a key the user just made. The server registers it with the first
   * value saved under it, so the next load drops one that was never saved.
   */
  add(key: MetaKeyDefDto): void;
  /** Loads the keys again. A failure keeps the last list. */
  refresh(): void;
}

export const [useMetaKeys, provideMetaKeys] = createContext<MetaKeyStore>();

const NONE: readonly MetaKeyDefDto[] = [];

/**
 * Loads the keys now, on `refresh` and whenever the window regains focus, when a
 * key the CLI registered first matters. Call it while a component initialises.
 */
export function metaKeyStore(): MetaKeyStore {
  const loaded = resource(
    () => 'list_metadata_keys' as const,
    async (command) => (await call(command)).value,
  );
  const refresh = () => loaded.refetch();
  $effect(() => on(window, 'focus', refresh));
  const stored = $derived(loaded.value ?? NONE);
  // Each load starts the list afresh.
  let list = $derived(stored);
  return {
    get list() {
      return list;
    },
    add(key) {
      list = [...list, key];
    },
    refresh,
  };
}
