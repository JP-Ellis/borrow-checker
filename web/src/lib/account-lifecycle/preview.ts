/** What a lifecycle panel's preview allows and says. */
import type { AccountRef, IsoDate } from '#lib/api/generated/contract.ts';
import type { Resource } from '#lib/resource.svelte.ts';

export type Preview =
  /** The close date is missing, so there is nothing to preview. */
  | { state: 'undated' }
  | { state: 'loading' }
  | { state: 'failed'; message: string }
  /** `cascade` holds the descendants the action would carry with it. */
  | { state: 'ready'; cascade: readonly AccountRef[] };

/** What `preview` says about its current key. */
export function previewOf(
  preview: Pick<Resource<unknown, { cascade: readonly AccountRef[] }>, 'value' | 'error' | 'busy'>,
): Preview {
  if (preview.busy) return { state: 'loading' };
  if (preview.error) return { state: 'failed', message: preview.error.message };
  if (preview.value === undefined) return { state: 'loading' };
  return { state: 'ready', cascade: preview.value.cascade };
}

/**
 * Whether the action may run. A cascade needs its "these too" box ticked. A
 * failed preview does not block, because the write itself refuses a descendant
 * that is in the way.
 */
export function canConfirm(preview: Preview, ticked: boolean): boolean {
  switch (preview.state) {
    case 'undated':
    case 'loading':
      return false;
    case 'failed':
      return true;
    case 'ready':
      return preview.cascade.length === 0 || ticked;
  }
}

/** The `cascade` flag to send: only for descendants the user saw and ticked. */
export function sendsCascade(preview: Preview, ticked: boolean): boolean {
  return preview.state === 'ready' && preview.cascade.length > 0 && ticked;
}

/** The warning for `count` postings dated after `on`, or `null` for none. */
export function postingsAfter(count: number, on: IsoDate): string | null {
  if (count === 0) return null;
  return count === 1 ? `1 posting falls after ${on}` : `${count} postings fall after ${on}`;
}
