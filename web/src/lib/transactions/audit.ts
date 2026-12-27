/** The audit trail as a list of rows. */
import type { AuditEntry, IsoTimestamp } from '#lib/api/generated/contract.ts';

export interface AuditRow {
  /** `HH:MM` in the browser's zone, or `null` at the same instant as the row above. */
  time: string | null;
  kind: string;
  message: string;
}

/** One row per entry, in the order given. */
export function auditRows(entries: readonly AuditEntry[]): AuditRow[] {
  return entries.map(({ time, kind, message }, i) => ({
    time: entries[i - 1]?.time === time ? null : clockTime(time),
    kind,
    message,
  }));
}

function clockTime(time: IsoTimestamp): string {
  const at = new Date(time);
  return [at.getHours(), at.getMinutes()].map((part) => String(part).padStart(2, '0')).join(':');
}
