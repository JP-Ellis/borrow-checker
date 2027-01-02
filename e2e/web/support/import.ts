/**
 * Mocked import commands and the bodies they answer with, which follow the
 * serde shapes pinned by bc-api's import snapshots.
 */
import type { Page } from '@playwright/test';
import { reply } from './rpc.js';

/** Every discard count, at zero. */
export const COUNTS = {
  removed_postings: 0, removed_transactions: 0, detached_adopted: 0, freed_tombstones: 0,
  other_batch_references_removed: 0, other_batch_references_tombstoned: 0, edited_postings: 0,
  reconciled_postings: 0, flagged_postings: 0, removed_tags: 0, kept_tags: 0,
  removed_accounts: 0, kept_accounts: 0, reverted_fields: 0,
  reverted_edits: 0, kept_edits: 0, kept_added_postings: 0, restored_transactions: 0,
};

/** A finished batch of `mock-bank`. */
export const BATCH = {
  id: 'batch-0001', profile: 'mock-bank', importer: 'csv',
  started_at: '2026-10-10T01:00:00Z', finished_at: '2026-10-10T01:00:05Z',
  state: { kind: 'complete' },
  counts: { new_transactions: 4, attached_postings: 0, skipped_postings: 0, unresolved_account_postings: 0, unresolved_commodity_postings: 0, other_skipped_postings: 0 },
  discard: null,
};

/** A leg a commit would write. */
export const LEG = { account: 'Assets:Mock Bank:Checking', amount: { value: '-12.00', currency_code: 'AUD' }, fate: { kind: 'new' } };

/** Data row `n` of the statement, with one leg. */
export function row(n: number, fate: object, extra: object = {}): object {
  return {
    location: `statement.csv data row ${n}`, date: '2026-01-05', description: `Woolworths Metro ${n}`,
    fate, legs: [LEG], diagnostics: [], ...extra,
  };
}

/** An `ImportPreview` of `rows` with every count at zero. */
export function previewBody(rows: object[], extra: object = {}): object {
  return {
    profile: 'mock-bank', fingerprint: '00000000000000aa', sources: [],
    new_transactions: 0, attached_postings: 0, already_imported: 0, skipped_postings: 0,
    unresolved_account_postings: 0, unresolved_commodity_postings: 0, other_skipped_postings: 0,
    skipped_rejected: 0, unresolved_accounts: [], unresolved_commodities: [], skips_by_cause: [], warnings: [],
    would_create_accounts: [], declared: [], would_create_tags: [], account_totals: [], rows,
    balance_checks: [], other_diagnostics: [], metadata_fill: null, ...extra,
  };
}

/** A `CommitResult` for a run that wrote `batch-0002`. */
export function importedBody(extra: object = {}): object {
  return {
    kind: 'imported', batch_id: 'batch-0002', sources: [], new_transactions: 0, attached_postings: 0,
    skipped_postings: 0, unresolved_account_postings: 0, unresolved_commodity_postings: 0, other_skipped_postings: 0,
    skipped_rejected: 0, skips_by_cause: [], unresolved_accounts: [], unresolved_commodities: [],
    created_tags: [], created_accounts: [], declared: [], balance_checks: [], metadata_fill: null, snapshot: null,
    ...extra,
  };
}

/** Serves a profile that can run and one whose importer is missing. */
export async function serveProfiles(page: Page, documentsRootSet = true): Promise<void> {
  await page.route('**/rpc/list_import_profiles', (route) => route.fulfill({ json: reply({
    documents_root_set: documentsRootSet,
    profiles: [
      { id: 'profile_1', created_at: '2026-01-05T09:00:00Z', name: 'mock-bank', importer: 'csv', installed: true, config_text: '{\n  "account": "123456789"\n}' },
      { id: 'profile_2', created_at: '2026-01-05T09:00:00Z', name: 'mock-card', importer: 'ofx', installed: false, config_text: '' },
    ],
  }) }));
}

/** Serves `list_import_batches` from `batches()`, read on every call. */
export async function serveBatches(page: Page, batches: () => object[]): Promise<void> {
  await page.route('**/rpc/list_import_batches', (route) => route.fulfill({ json: reply(batches()) }));
}
