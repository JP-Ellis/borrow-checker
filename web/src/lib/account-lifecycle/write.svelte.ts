import { onDestroy } from 'svelte';
import { asApiError } from '#lib/resource.svelte.ts';
import { useCatalog } from '#lib/stores/catalog.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';

/** The lifecycle writes of one account, which run one at a time. */
export interface LifecycleWrite {
  readonly busy: boolean;
  /** Why the last write failed, until the next one starts or `clear` runs. */
  readonly error: string | undefined;
  /**
   * Runs `command` unless a write is running. `ondone` runs if it succeeds and
   * the component is still there. `action` names it, such as `close Savings`.
   */
  run(action: string, command: () => Promise<unknown>, ondone?: () => void): Promise<void>;
  clear(): void;
}

/**
 * Every success refreshes the catalog and bumps the write epoch, whether or
 * not the component is still there. A failure that arrives after it has gone
 * shows as a toast. Call it while a component initialises.
 */
export function lifecycleWrite(): LifecycleWrite {
  const catalog = useCatalog();
  const writes = useWriteEpoch();
  const toasts = useToasts();
  let busy = $state(false);
  let error = $state<string>();
  let mounted = true;
  onDestroy(() => (mounted = false));

  return {
    get busy() {
      return busy;
    },
    get error() {
      return error;
    },
    async run(action, command, ondone) {
      if (busy) return;
      busy = true;
      error = undefined;
      try {
        await command();
      } catch (cause) {
        const { message } = asApiError(cause);
        if (mounted) error = message;
        else toasts.pushSticky('error', `Couldn't ${action}: ${message}`);
        return;
      } finally {
        busy = false;
      }
      writes.bump();
      catalog.refresh();
      if (mounted) ondone?.();
    },
    clear() {
      error = undefined;
    },
  };
}
