/** Invented backups for tests and QA pages. */
import type { BackupInfo, BackupSettings } from '#lib/api/generated/contract.ts';

export const BACKUP_SETTINGS: BackupSettings = {
  dir: null,
  retain_count: 5,
  retain_days: null,
  auto_pre_migration: true,
};

export function backup(kind: string, stamp: string, size_bytes = 1024): BackupInfo {
  const file_name = `${stamp}.${kind}.sqlite`;
  return {
    file_name,
    path: `/backups/ledger_x/${file_name}`,
    kind,
    created_at: '2026-07-01T02:00:00',
    size_bytes,
  };
}
