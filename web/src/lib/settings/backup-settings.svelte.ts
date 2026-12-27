import { type BackupSettings, call } from '#lib/api/generated/contract.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import { isDirty, readSettings, type SettingsText, settingsText } from './backup.ts';

/** The backup settings as the form holds them, staged until `save`. */
export class BackupSettingsDraft {
  readonly #loaded: () => BackupSettings | undefined;
  #stored = $derived.by(() => this.#loaded());
  /** `undefined` until the settings load. */
  text: SettingsText | undefined = $derived(this.#stored && settingsText(this.#stored));
  #saving = $state(false);
  #error = $state<string>();
  readonly #failed: (message: string) => void;

  /** `failed` runs for a save that failed. */
  constructor(loaded: () => BackupSettings | undefined, failed: (message: string) => void) {
    this.#loaded = loaded;
    this.#failed = failed;
  }

  readonly dirty: boolean = $derived(
    this.#stored !== undefined && this.text !== undefined && isDirty(this.#stored, this.text),
  );

  /** What Save would write, or `null` while a limit does not parse. */
  readonly #draft: BackupSettings | null = $derived(this.text ? readSettings(this.text) : null);

  /** Whether Save has something it can write. */
  get valid(): boolean {
    return this.#draft !== null;
  }

  get saving(): boolean {
    return this.#saving;
  }

  /** Why the last save failed. */
  get error(): string | undefined {
    return this.#error;
  }

  edit(fields: Partial<SettingsText>): void {
    if (this.text !== undefined) this.text = { ...this.text, ...fields };
  }

  discard(): void {
    this.text = this.#stored && settingsText(this.#stored);
    this.#error = undefined;
  }

  async save(): Promise<void> {
    const settings = this.#draft;
    if (settings === null || this.#saving) return;
    this.#saving = true;
    this.#error = undefined;
    try {
      await call('update_backup_settings', { settings });
      this.#stored = settings;
    } catch (cause) {
      this.#error = `Couldn't save the backup settings: ${asApiError(cause).message}`;
      this.#failed(this.#error);
    } finally {
      this.#saving = false;
    }
  }
}
