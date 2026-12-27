/** In-app links the import page builds. */
import { encodeComponent } from '#lib/url-state.ts';

/** Settings with the currency registry open. */
export const CURRENCIES_HREF = '/settings?section=currencies';

/**
 * The import page with batch `batch` highlighted in History, and its discard
 * armed when `armDiscard` is set.
 */
export function historyHref(batch: string, armDiscard: boolean): string {
  return `/import?batch=${encodeComponent(batch)}${armDiscard ? '&discard=1' : ''}`;
}

/** Settings → Backup with the backup at `path` highlighted. */
export function backupHref(path: string): string {
  return `/settings?section=backup&backup=${encodeComponent(path)}`;
}
