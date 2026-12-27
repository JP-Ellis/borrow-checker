import { untrack } from 'svelte';
import { ApiError } from '#lib/api/generated/contract.ts';

export interface Resource<K, T> {
  /**
   * The last success. It stays while a new key loads, and after a failure, so
   * it can belong to the previous key. A caller showing figures must compare
   * `valueKey` with its current key.
   */
  readonly value: T | undefined;
  /** The key `value` answers. */
  readonly valueKey: K | undefined;
  /**
   * The current key's last failure. A new key clears it at once. A refetch of
   * the same key keeps it until one succeeds.
   */
  readonly error: ApiError | undefined;
  /** Whether the current key's request is outstanding. */
  readonly busy: boolean;
  refetch(): void;
}

/**
 * Loads `load(key())` now and whenever the key changes. An `undefined` key
 * loads nothing and clears `value`. Call it while a component initialises.
 *
 * Keys compare by their JSON, so the key must hold everything the request
 * depends on. A reply for a key that is no longer current is dropped. Until the
 * current key's reply arrives, `value` answers `valueKey` and `busy` is true.
 */
export function resource<K, T>(
  key: () => K | undefined,
  load: (key: K) => Promise<T>,
): Resource<K, T> {
  let attempt = $state(0);
  let success = $state.raw<{ key: K; value: T }>();
  let failure = $state.raw<{ json: string; error: ApiError }>();
  let settled = $state.raw<string>();

  const json = $derived(JSON.stringify(key()) as string | undefined);
  // Names one request. `busy` derives from it, so it turns true with the key,
  // before the effect below has run.
  const request = $derived(json === undefined ? undefined : `${attempt}:${json}`);

  $effect(() => {
    const id = request;
    const requested = json;
    // Else a return to the last settled key would not be busy while it reloads.
    settled = undefined;
    if (id === undefined || requested === undefined) {
      success = undefined;
      failure = undefined;
      return;
    }
    let live = true;
    const settle = (apply: () => void) => {
      // The key can change before this effect runs again to clear `live`.
      if (!live || request !== id) return;
      apply();
      settled = id;
    };
    untrack(() => {
      // Returning to a key later must not bring its old failure back.
      if (failure?.json !== requested) failure = undefined;
      const current = $state.snapshot(key()) as K;
      attemptLoad(load, current).then(
        (value) =>
          settle(() => {
            success = { key: current, value };
            failure = undefined;
          }),
        (cause: unknown) =>
          settle(() => {
            failure = { json: requested, error: asApiError(cause) };
          }),
      );
    });
    return () => {
      live = false;
    };
  });

  return {
    get value() {
      return request === undefined ? undefined : success?.value;
    },
    get valueKey() {
      return request === undefined ? undefined : success?.key;
    },
    get error() {
      return failure?.json === json ? failure?.error : undefined;
    },
    get busy() {
      return request !== undefined && request !== settled;
    },
    refetch() {
      attempt = untrack(() => attempt) + 1;
    },
  };
}

/** Runs `load`, so that one that throws at once rejects like any other. */
async function attemptLoad<K, T>(load: (key: K) => Promise<T>, key: K): Promise<T> {
  return load(key);
}

/** A rejection as an `ApiError`, which every rejection of `call` already is. */
export function asApiError(cause: unknown): ApiError {
  if (cause instanceof ApiError) return cause;
  return new ApiError({ kind: 'internal', detail: String(cause) }, { cause });
}
