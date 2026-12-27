/** What the Backup section reads, writes and says. */
import type { BackupInfo, BackupSettings } from '#lib/api/generated/contract.ts';
import { parseInteger } from '#lib/integer.ts';

const UNITS = ['KB', 'MB', 'GB', 'TB', 'PB'];

/** A size in units of 1024, such as `1.2 MB`. */
export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit + 1 < UNITS.length) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(1)} ${UNITS[unit]}`;
}

/**
 * Whether a `?backup=` value names `backup`: the same path, or the same file
 * name when the directory is spelt differently.
 */
export function isHighlighted(
  { path, file_name }: Pick<BackupInfo, 'path' | 'file_name'>,
  wanted: string | null,
): boolean {
  if (wanted === null || wanted === '') return false;
  return path === wanted || wanted.split(/[/\\]/).at(-1) === file_name;
}

/** Whether a `?backup=` value names a backup that `listed` lacks. */
export function isMissing(wanted: string | null, listed: readonly BackupInfo[]): boolean {
  return (
    wanted !== null && wanted !== '' && !listed.some((backup) => isHighlighted(backup, wanted))
  );
}

// MARK: Settings form

/** The settings as the form holds them. A blank limit is no limit. */
export interface SettingsText {
  dir: string;
  retainCount: string;
  retainDays: string;
  autoPreMigration: boolean;
}

export function settingsText(settings: BackupSettings): SettingsText {
  return {
    dir: settings.dir ?? '',
    retainCount: settings.retain_count?.toString() ?? '',
    retainDays: settings.retain_days?.toString() ?? '',
    autoPreMigration: settings.auto_pre_migration,
  };
}

/** The largest limit the server can hold, a `u32`. */
const MAX_LIMIT = 4_294_967_295;

/** A limit, `null` for a blank one, or `undefined` for text that is not one. */
export function parseLimit(text: string): number | null | undefined {
  const trimmed = text.trim();
  if (trimmed === '') return null;
  const value = parseInteger(trimmed);
  return value !== null && value >= 0 && value <= MAX_LIMIT ? value : undefined;
}

/** The settings `text` states, or `null` while a limit does not parse. */
export function readSettings(text: SettingsText): BackupSettings | null {
  const retain_count = parseLimit(text.retainCount);
  const retain_days = parseLimit(text.retainDays);
  if (retain_count === undefined || retain_days === undefined) return null;
  return {
    dir: text.dir.trim() === '' ? null : text.dir,
    retain_count,
    retain_days,
    auto_pre_migration: text.autoPreMigration,
  };
}

/** Whether `text` states anything other than `stored`. */
export function isDirty(stored: BackupSettings, text: SettingsText): boolean {
  const read = readSettings(text);
  return (
    read === null ||
    read.dir !== stored.dir ||
    read.retain_count !== stored.retain_count ||
    read.retain_days !== stored.retain_days ||
    read.auto_pre_migration !== stored.auto_pre_migration
  );
}
