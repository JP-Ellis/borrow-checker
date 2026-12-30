/** The sections of the settings page, in the order their buttons show. */
export const SECTIONS = [
  { id: 'general', label: 'General' },
  { id: 'currencies', label: 'Currencies' },
  { id: 'accounts', label: 'Accounts' },
  { id: 'backup', label: 'Backup' },
  { id: 'transfers', label: 'Transfers' },
  { id: 'access', label: 'Access' },
] as const;

export type SettingsSection = (typeof SECTIONS)[number]['id'];

/** The section a `?section=` value names, or General for any other value. */
export function sectionFromQuery(value: string | null): SettingsSection {
  return SECTIONS.find(({ id }) => id === value)?.id ?? 'general';
}
