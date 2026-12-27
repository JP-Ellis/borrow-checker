import { createContext, untrack } from 'svelte';

/**
 * A count of writes made outside the page on screen, such as the shell's
 * new-transaction overlay. A resource whose key reads `value` refetches after
 * each one.
 */
export class WriteEpoch {
  #value = $state(0);

  get value(): number {
    return this.#value;
  }

  bump(): void {
    this.#value = untrack(() => this.#value) + 1;
  }
}

export const [useWriteEpoch, provideWriteEpoch] = createContext<WriteEpoch>();
