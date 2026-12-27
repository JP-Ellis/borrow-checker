import { ApiError, call, type DiscardCounts } from '#lib/api/generated/contract.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import type { ToastKind } from '#lib/stores/toasts.svelte.ts';
import { classify, sameCounts } from './discard.ts';
import { isDiscarded } from './history.ts';

interface Effects {
  /** Runs after a discard, and after one that found the batch discarded. */
  written: () => void;
  notify: (kind: ToastKind, message: string) => void;
}

/**
 * Which History row is open or armed, and the discard in flight. It outlives
 * the rows, so a History that reloads or fails loses none of it.
 */
export class Discards {
  /** The batch whose details show. */
  expanded = $state<string | null>(null);
  /** The batch whose discard panel shows. */
  armed = $state<string | null>(null);
  /** The batch whose `discard_batch` call is in flight. */
  inFlight = $state<string | null>(null);
  /** The batch last discarded, if its counts differ from its preview. */
  countsChanged = $state<string | null>(null);
  /** Why the armed batch's discard failed. */
  failure = $state.raw<{ batch: string; message: string } | null>(null);

  readonly #effects: Effects;

  constructor(effects: Effects) {
    this.#effects = effects;
  }

  toggle(batch: string): void {
    this.expanded = this.expanded === batch ? null : batch;
  }

  arm(batch: string): void {
    if (this.armed === batch) return;
    this.armed = batch;
    this.failure = null;
  }

  disarm(): void {
    this.armed = null;
    this.failure = null;
  }

  /**
   * Discards `batch`, which was previewed to change `previewed`. Does nothing
   * while another discard is in flight. Resolves to whether a later batch now
   * blocks it.
   */
  async confirm(batch: string, previewed: DiscardCounts): Promise<{ blocked: boolean }> {
    if (this.inFlight !== null) return { blocked: false };
    this.inFlight = batch;
    const outcome = await call('discard_batch', { batch }).then(({ value }) => value, asApiError);
    const blocked = outcome instanceof ApiError && (await this.#failed(batch, outcome));
    if (!(outcome instanceof ApiError)) {
      this.countsChanged = sameCounts(previewed, outcome.counts) ? null : batch;
      this.expanded = batch;
      this.#finish(batch);
    }
    this.inFlight = null;
    return { blocked };
  }

  /** Reports a failed discard. Resolves to whether a later batch blocks it. */
  async #failed(batch: string, error: ApiError): Promise<boolean> {
    // The call may have failed because the batch was discarded elsewhere.
    const nowDiscarded = await call('list_import_batches').then(
      ({ value }) => value.some((b) => b.id === batch && isDiscarded(b)),
      () => false,
    );
    const failure = classify(error, nowDiscarded);
    switch (failure.kind) {
      case 'blocked':
        return true;
      case 'already_discarded':
        this.#effects.notify('info', 'That batch was already discarded. History is up to date.');
        this.#finish(batch);
        return false;
      case 'other':
        if (this.armed === batch) this.failure = { batch, message: failure.message };
        else this.#effects.notify('error', `Could not discard the batch: ${failure.message}`);
        return false;
    }
  }

  #finish(batch: string): void {
    if (this.armed === batch) this.disarm();
    this.#effects.written();
  }
}
