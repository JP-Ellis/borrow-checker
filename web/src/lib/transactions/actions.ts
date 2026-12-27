/** What the delete and reverse confirmations say. */
import type {
  ApiError,
  AuditEntry,
  DeleteOutcome,
  IsoDate,
  TransactionProvenance,
} from '#lib/api/generated/contract.ts';

/** What a confirmation asked the server: `undefined` until the answer, `'failed'` without one. */
export type Lookup<T> = T | 'failed' | undefined;

// MARK: Delete

export function deleteHeadline(provenance: Lookup<TransactionProvenance>): string {
  if (provenance === undefined) return 'Checking import history…';
  if (provenance === 'failed') {
    return 'Delete this transaction? Its import history could not be read.';
  }
  if (provenance.rows === 0) return 'Delete this transaction?';
  return `Imported from ${provenance.accounts.join(', ')}.`;
}

/** Whether to ask what a later import does with the transaction. One entered by hand has none. */
export function mayBeImported(provenance: Lookup<TransactionProvenance>): boolean {
  if (provenance === undefined) return false;
  return provenance === 'failed' || provenance.rows > 0;
}

export function deleteWarnings(reconciled: boolean, dirty: boolean): string[] {
  const warnings: string[] = [];
  if (reconciled) {
    warnings.push('This transaction is reconciled; deleting it changes a reconciled balance.');
  }
  if (dirty) warnings.push('Unsaved edits will be discarded.');
  return warnings;
}

/** What was deleted with the transaction `id`, and what an import of it will do. */
export function deletedText(outcome: DeleteOutcome, id: string): string {
  const { references_kept, references_forgotten, reversals_deleted: reversals } = outcome;
  let also = '';
  if (reversals > 0) also = reversals === 1 ? ', and its reversal' : `, and ${reversals} reversals`;
  if (references_kept > 0) {
    return (
      `Deleted${also}. A re-import will skip it; ` +
      `\`borrow-checker import rejected release ${id}\` undoes that.`
    );
  }
  if (references_forgotten > 0) return `Deleted${also}. A re-import will recreate it.`;
  return `Transaction deleted${also}.`;
}

// MARK: Reverse

/** Whether the audit trail records a reversal. */
export function alreadyReversed(entries: readonly AuditEntry[]): boolean {
  return entries.some(({ kind }) => kind === 'reverse');
}

/** `reversed` is whether the transaction has a reversal, and `date` the one a new reversal takes. */
export function reverseHeadline(date: IsoDate, reversed: Lookup<boolean>): string {
  return reversed === undefined
    ? 'Checking for an earlier reversal…'
    : `Add a reversing transaction dated ${date}?`;
}

export function reverseWarnings(reversed: Lookup<boolean>, dirty: boolean): string[] {
  const warnings: string[] = [];
  if (reversed === true) warnings.push('This transaction has already been reversed.');
  if (reversed === 'failed') warnings.push("Couldn't check whether this was already reversed.");
  if (dirty) {
    warnings.push('Unsaved edits are not part of the reversal; it negates the saved transaction.');
  }
  return warnings;
}

// MARK: Failure

/** Why the transaction could not be deleted or reversed. */
export function actionErrorText(verb: 'delete' | 'reverse', { error, message }: ApiError): string {
  let detail = message;
  if (error.kind === 'not_found') detail = 'it no longer exists.';
  if (error.kind === 'validation') detail = error.detail;
  if (error.kind === 'conflict') {
    detail = 'it changed since you opened it. Reload and try again.';
  }
  return `Couldn't ${verb}: ${detail}`;
}
