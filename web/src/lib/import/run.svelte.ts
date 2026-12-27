import { type ApiError, call } from '#lib/api/generated/contract.ts';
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

interface Effects {
  /** Runs after a commit that wrote, or may have. */
  written: () => void;
  releaseFailed: (error: ApiError) => void;
}

/** The one import run the page shows, in the row of the profile it belongs to. */
export class ImportRun {
  /** The profile whose row is open. */
  active = $state<string | null>(null);
  state = $state.raw<RunState>({ kind: 'idle' });
  /** The fates the rows table shows, kept until another profile is previewed. */
  filter = $state.raw<FateFilter>(DEFAULT_FILTER);

  readonly #effects: Effects;
  #lastPreview = 0;

  constructor(effects: Effects) {
    this.#effects = effects;
  }

  /**
   * Previews `profile`. It replaces a preview in flight, whose answer is then
   * dropped, and does nothing while a commit or release is in flight.
   */
  async preview(profile: string): Promise<void> {
    if (isWriting(this.state)) return;
    if (this.active !== profile) this.filter = DEFAULT_FILTER;
    this.active = profile;
    await this.#load(profile);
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
