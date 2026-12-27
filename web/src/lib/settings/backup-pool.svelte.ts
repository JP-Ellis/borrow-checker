import { type ApiError, type BackupInfo, call } from '#lib/api/generated/contract.ts';
import { asApiError } from '#lib/resource.svelte.ts';

interface Effects {
  /** Runs after a call that may have changed the pool. */
  changed: () => void;
  /** Runs for each call that failed. */
  failed: (message: string) => void;
  /** Reloads the page. */
  reload: () => void;
}

/** What to tell the user about the last action. */
export interface PoolMessage {
  kind: 'error' | 'status';
  text: string;
}

/** The backups of the open ledger. One action runs at a time. */
export class BackupPool {
  readonly #loaded: () => readonly BackupInfo[] | undefined;
  /** Turns a reload that brings nothing new into no change. */
  readonly #lastLoad = $derived.by(() => this.#loaded());
  /** A delete leaves this list at once, before the next load. */
  #backups = $derived(this.#lastLoad);
  #busy = $state(false);
  #message = $state.raw<PoolMessage | null>(null);
  readonly #effects: Effects;

  constructor(loaded: () => readonly BackupInfo[] | undefined, effects: Effects) {
    this.#loaded = loaded;
    this.#effects = effects;
  }

  /** `undefined` until the list loads. */
  get backups(): readonly BackupInfo[] | undefined {
    return this.#backups;
  }

  get busy(): boolean {
    return this.#busy;
  }

  get message(): PoolMessage | null {
    return this.#message;
  }

  create(): Promise<void> {
    return this.#run(async () => {
      await call('backup_database').catch((cause: unknown) =>
        this.#fail(
          asApiError(cause),
          'the backup may have been made. Check the list before you make another',
        ),
      );
      this.#effects.changed();
    });
  }

  delete({ file_name }: BackupInfo): Promise<void> {
    return this.#run(async () => {
      await call('delete_backup', { file_name }).then(
        () => {
          this.#backups = this.#backups?.filter((backup) => backup.file_name !== file_name);
        },
        (cause: unknown) =>
          this.#fail(
            asApiError(cause),
            `${file_name} may have been deleted. Check the list before you try again`,
          ),
      );
      this.#effects.changed();
    });
  }

  /**
   * Restores a backup, which makes the server exit and start again, then
   * reloads the page. Says so if the server does not come back.
   */
  restore({ path }: BackupInfo): Promise<void> {
    return this.#run(async () => {
      try {
        await call('restore_database', { path });
      } catch (cause) {
        this.#fail(
          asApiError(cause),
          'the restore may have started. Reload this page and check the ledger before you restore again',
        );
        return;
      }
      this.#message = { kind: 'status', text: 'Restoring… the page will reload' };
      if (await serverReturned()) this.#effects.reload();
      else {
        this.#report('The server has not come back. Start it again, then reload this page.');
      }
    });
  }

  async #run(action: () => Promise<void>): Promise<void> {
    if (this.#busy) return;
    this.#busy = true;
    this.#message = null;
    await action();
    this.#busy = false;
  }

  #fail({ message, mayHaveRun }: ApiError, outcome: string): void {
    this.#report(mayHaveRun ? `No answer came (${message}), so ${outcome}.` : message);
  }

  #report(text: string): void {
    this.#message = { kind: 'error', text };
    this.#effects.failed(text);
  }
}

/** The wait before each question to a server that is restarting. */
const POLL_MS = 1_000;

/** The longest wait for one answer. A proxy can hold a request open. */
const ANSWER_MS = 5_000;

/** How long a restart can take before the user hears of it. */
const PATIENCE_MS = 60_000;

/** Resolves to `true` once the server answers, or `false` if it stays away. */
async function serverReturned(): Promise<boolean> {
  const giveUpAt = performance.now() + PATIENCE_MS;
  while (performance.now() < giveUpAt) {
    await sleep(POLL_MS);
    const answered = call('get_settings').then(
      () => true,
      () => false,
    );
    if (await Promise.race([answered, sleep(ANSWER_MS).then(() => false)])) return true;
  }
  return false;
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
