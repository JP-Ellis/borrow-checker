import { onDestroy } from 'svelte';
import type { ApiError, Reply } from '#lib/api/generated/contract.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';

/** The part of a budget's detail that starts a write, and shows why it failed. */
export type WritePlace = 'form' | 'remove' | 'archive';

/** The writes of one budget, which run one at a time. */
export interface BudgetWrite {
  /** Where the running write was started, or `null`. */
  readonly running: WritePlace | null;
  /** Why the last write failed, if it was started at `place`. */
  errorAt(place: WritePlace): string | undefined;
  /**
   * Runs `command` unless a write is running. `ondone` takes the reply if the
   * component is still there. `action` names the write, such as `save the
   * revision`.
   */
  run<T>(
    place: WritePlace,
    action: string,
    command: () => Promise<Reply<T>>,
    ondone: (reply: Reply<T>) => void,
  ): Promise<void>;
  clear(): void;
}

/**
 * Every success bumps the write epoch. So does a write that got no answer,
 * since the page is then out of date if it ran. What a component that has gone
 * would have shown becomes a toast. Call it while a component initialises.
 */
export function budgetWrite(): BudgetWrite {
  const writes = useWriteEpoch();
  const toasts = useToasts();
  let running = $state<WritePlace | null>(null);
  let failure = $state.raw<{ place: WritePlace; text: string }>();
  let mounted = true;
  onDestroy(() => (mounted = false));

  return {
    get running() {
      return running;
    },
    errorAt: (place) => (failure?.place === place ? failure.text : undefined),
    async run(place, action, command, ondone) {
      if (running !== null) return;
      running = place;
      failure = undefined;
      try {
        const reply = await command();
        writes.bump();
        if (mounted) ondone(reply);
        else if (reply.warnings.length > 0) {
          const lines = reply.warnings.map(({ message }) => message);
          toasts.pushSticky('warn', ['Budget saved with warnings', ...lines].join('\n'));
        }
      } catch (cause) {
        const error = asApiError(cause);
        const text = failureText(action, error);
        if (error.mayHaveRun) writes.bump();
        if (mounted) failure = { place, text };
        else toasts.pushSticky('error', text);
      } finally {
        running = null;
      }
    },
    clear() {
      failure = undefined;
    },
  };
}

/** Why a write failed, or that it may have gone through all the same. */
export function failureText(action: string, cause: ApiError): string {
  const { error, message, mayHaveRun } = cause;
  const reason = (error.kind === 'validation' ? error.detail : message).replace(/\.+$/, '');
  if (!mayHaveRun) return `Couldn't ${action}: ${reason}`;
  return (
    `No answer came to the request to ${action}, so it may have gone through: ${reason}. ` +
    'Check the budget before you try again.'
  );
}
