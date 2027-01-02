/** Invented import replies for tests and QA pages: each builder patches an empty one. */
import type {
  DecimalString,
  DiscardCounts,
  ImportBatchInfo,
  ImportPreview,
  ImportResult,
  PreviewLeg,
  PreviewRow,
  RowFateInfo,
} from '#lib/api/generated/contract.ts';

export function preview(patch: Partial<ImportPreview> = {}): ImportPreview {
  return {
    profile: 'everyday',
    fingerprint: '00000000000000aa',
    sources: [],
    new_transactions: 0,
    attached_postings: 0,
    already_imported: 0,
    skipped_postings: 0,
    unresolved_account_postings: 0,
    unresolved_commodity_postings: 0,
    other_skipped_postings: 0,
    skipped_rejected: 0,
    unresolved_accounts: [],
    unresolved_commodities: [],
    skips_by_cause: [],
    warnings: [],
    would_create_accounts: [],
    declared: [],
    would_create_tags: [],
    account_totals: [],
    rows: [],
    balance_checks: [],
    other_diagnostics: [],
    metadata_fill: null,
    ...patch,
  };
}

export function row(fate: RowFateInfo, patch: Partial<PreviewRow> = {}): PreviewRow {
  return {
    location: 'statement.csv data row 1',
    date: '2026-01-05',
    description: 'Woolworths Metro',
    fate,
    legs: [],
    diagnostics: [],
    drift: null,
    ...patch,
  };
}

export function leg(patch: Partial<PreviewLeg> = {}): PreviewLeg {
  return {
    account: 'Expenses:Groceries',
    amount: null,
    fate: { kind: 'new' },
    tombstone: null,
    ...patch,
  };
}

export function aud(value: string) {
  return { value: value as DecimalString, currency_code: 'AUD' };
}

/** What a run that wrote `batch-0001` reports. */
export function importResult(patch: Partial<ImportResult> = {}): ImportResult {
  return {
    batch_id: 'batch-0001',
    sources: [],
    new_transactions: 0,
    attached_postings: 0,
    skipped_postings: 0,
    unresolved_account_postings: 0,
    unresolved_commodity_postings: 0,
    other_skipped_postings: 0,
    skipped_rejected: 0,
    skips_by_cause: [],
    unresolved_accounts: [],
    unresolved_commodities: [],
    created_tags: [],
    created_accounts: [],
    declared: [],
    balance_checks: [],
    metadata_fill: null,
    snapshot: null,
    ...patch,
  };
}

/** A complete batch, `batch-0001` of profile `everyday`. */
export function batch(patch: Partial<ImportBatchInfo> = {}): ImportBatchInfo {
  return {
    id: 'batch-0001',
    profile: 'everyday',
    importer: 'csv',
    started_at: '2026-10-10T01:00:00Z',
    finished_at: '2026-10-10T01:00:05Z',
    state: { kind: 'complete' },
    counts: {
      new_transactions: 42,
      attached_postings: 3,
      skipped_postings: 7,
      unresolved_account_postings: 4,
      unresolved_commodity_postings: 2,
      other_skipped_postings: 1,
    },
    discard: null,
    ...patch,
  };
}

export function discardCounts(patch: Partial<DiscardCounts> = {}): DiscardCounts {
  return {
    removed_postings: 0,
    removed_transactions: 0,
    detached_adopted: 0,
    freed_tombstones: 0,
    other_batch_references_removed: 0,
    other_batch_references_tombstoned: 0,
    edited_postings: 0,
    reconciled_postings: 0,
    flagged_postings: 0,
    removed_tags: 0,
    kept_tags: 0,
    removed_accounts: 0,
    kept_accounts: 0,
    reverted_fields: 0,
    reverted_edits: 0,
    kept_edits: 0,
    kept_added_postings: 0,
    restored_transactions: 0,
    ...patch,
  };
}
