import { type ApiError, call, upload } from '#lib/api/generated/contract.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import {
  afterCommit,
  afterPreview,
  DEFAULT_FILTER,
  type FateFilter,
  isWriting,
  mayHaveWritten,
  type RunState,
} from './model.ts';
import {
  afterUpload,
  type FileStatus,
  type FileUpload,
  isOnServer,
  sizeProblem,
} from './upload.ts';

interface Effects {
  /** Runs after a commit that wrote, or may have. */
  written: () => void;
  releaseFailed: (error: ApiError) => void;
  /** Runs when files were chosen while a call that writes was in flight. */
  uploadNotStarted: () => void;
  /** Runs when an upload ends after `leave`, since no page shows its report. */
  uploadedAfterLeaving: (profile: string, files: readonly FileUpload[]) => void;
}

/** The one import run the page shows, in the row of the profile it belongs to. */
export class ImportRun {
  /** The profile whose row is open. */
  active = $state<string | null>(null);
  state = $state.raw<RunState>({ kind: 'idle' });
  /** The fates the rows table shows, kept until another profile is previewed. */
  filter = $state.raw<FateFilter>(DEFAULT_FILTER);
  /** The files last uploaded for the open profile, in the order chosen. */
  uploads = $state.raw<readonly FileUpload[]>([]);

  readonly #effects: Effects;
  #lastPreview = 0;
  #left = false;

  constructor(effects: Effects) {
    this.#effects = effects;
  }

  /**
   * Previews `profile`. It replaces a preview in flight, whose answer is then
   * dropped, and does nothing while a commit or release is in flight.
   */
  async preview(profile: string): Promise<void> {
    if (isWriting(this.state)) return;
    this.#open(profile);
    await this.#load(profile);
  }

  /**
   * Stores `files` where `profile` reads its statements, one at a time, then
   * previews the profile if any is on the server. If none is, the panel returns
   * to what it showed.
   */
  async upload(profile: string, files: readonly File[]): Promise<void> {
    if (isWriting(this.state)) {
      this.#effects.uploadNotStarted();
      return;
    }
    const kept = this.active === profile && this.state.kind !== 'previewing';
    const before: RunState = kept ? this.state : { kind: 'idle' };
    // Drops the answer of a preview in flight.
    this.#lastPreview++;
    this.#open(profile);
    this.state = { kind: 'uploading' };
    this.uploads = files.map(({ name }) => ({ name, status: { kind: 'waiting' } }));
    for (const [index, file] of files.entries()) {
      this.#setStatus(index, { kind: 'sending' });
      this.#setStatus(index, await send(profile, file));
    }
    this.state = before;
    if (this.#left) this.#effects.uploadedAfterLeaving(profile, this.uploads);
    else if (this.uploads.some(isOnServer)) await this.#load(profile);
  }

  /** The page has closed. An upload in flight still sends every file. */
  leave(): void {
    this.#left = true;
  }

  /** Commits the open preview. Does nothing unless one is open and idle. */
  async commit(): Promise<void> {
    if (this.state.kind !== 'previewed') return;
    const { preview } = this.state;
    // Before the call, so that a second click finds nothing to commit.
    this.state = { kind: 'committing', preview };
    const { profile, fingerprint } = preview;
    const next = afterCommit(
      await call('commit_import', { profile, fingerprint }).catch(asApiError),
    );
    this.state = next;
    if (mayHaveWritten(next)) this.#effects.written();
  }

  /**
   * Lets the next import offer a rejected row or leg again, then previews again.
   * A failure returns to the open preview. Does nothing unless one is open and
   * idle.
   */
  async release(target: string): Promise<void> {
    if (this.state.kind !== 'previewed') return;
    const { preview } = this.state;
    this.state = { kind: 'releasing', preview };
    try {
      await call('release_rejected_sources', { targets: [target] });
    } catch (cause) {
      this.#effects.releaseFailed(asApiError(cause));
      this.state = { kind: 'previewed', preview, changed: false };
      return;
    }
    await this.#load(preview.profile);
  }

  /** Closes the panel. */
  dismiss(): void {
    this.state = { kind: 'idle' };
    this.active = null;
    this.uploads = [];
  }

  #open(profile: string): void {
    if (this.active === profile) return;
    this.active = profile;
    this.filter = DEFAULT_FILTER;
    this.uploads = [];
  }

  #setStatus(index: number, status: FileStatus): void {
    this.uploads = this.uploads.map((file, i) => (i === index ? { ...file, status } : file));
  }

  async #load(profile: string): Promise<void> {
    const id = ++this.#lastPreview;
    this.state = { kind: 'previewing' };
    const outcome = await call('preview_import', { profile }).then(
      ({ value }) => value,
      asApiError,
    );
    if (id === this.#lastPreview) this.state = afterPreview(outcome);
  }
}

/** Uploads one file, unless it is too large to send. */
async function send(profile: string, file: File): Promise<FileStatus> {
  const reason = sizeProblem(file.size);
  if (reason !== null) return { kind: 'refused', reason };
  return afterUpload(await upload(profile, file).then(({ value }) => value, asApiError));
}
