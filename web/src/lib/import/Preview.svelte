<script lang="ts">
import type { ImportPreview } from '#lib/api/generated/contract.ts';
import Num from '#lib/components/Num.svelte';
import BalanceChecks from './BalanceChecks.svelte';
import Blockers from './Blockers.svelte';
import {
  commitLabel,
  declaredLine,
  diagnosticText,
  isBusy,
  skipWarning,
  summaryLine,
  TAG_HINT,
} from './model.ts';
import Rows from './Rows.svelte';
import type { ImportRun } from './run.svelte.ts';

interface Props {
  preview: ImportPreview;
  /** Whether a commit found the source changed and returned this preview. */
  changed: boolean;
  run: ImportRun;
}

/** What a commit would do, what stops it first. */
const { preview, changed, run }: Props = $props();

const label = $derived(commitLabel(preview));
const skipLine = $derived(skipWarning(preview));
const busy = $derived(isBusy(run.state));
const { would_create_accounts, declared, would_create_tags } = $derived(preview);
const repreview = () => run.preview(preview.profile);
</script>

<div class="panel" data-testid="import-preview">
  {#if changed}
    <p class="warn" role="status">The source changed since you previewed. Review again.</p>
  {/if}
  <p class="summary">{summaryLine(preview)}</p>
  <p class="muted">Nothing has been written.</p>
  <Blockers {preview} {busy} onrepreview={repreview} />
  {#if preview.warnings.length > 0}
    <div class="warnings" data-testid="import-warnings">
      {#each preview.warnings as { message }, i (i)}
        <p class="warn">{message}</p>
      {/each}
    </div>
  {/if}
  <BalanceChecks checks={preview.balance_checks} />

  {#if would_create_accounts.length > 0 || declared.length > 0 || would_create_tags.length > 0}
    <section aria-label="accounts and tags">
      <h3>Accounts and tags</h3>
      <ul>
        {#each would_create_accounts as account, i (i)}
          <li>Creates account <code>{account}</code></li>
        {/each}
      </ul>
      {#if declared.length > 0}
        <ul data-testid="import-declared">
          {#each declared as declaration, i (i)}
            <li>{declaredLine(declaration)}</li>
          {/each}
        </ul>
      {/if}
      {#if would_create_tags.length > 0}
        <ul>
          {#each would_create_tags as tag, i (i)}
            <li>Creates tag <code>{tag}</code></li>
          {/each}
        </ul>
        <p class="muted">{TAG_HINT}</p>
      {/if}
    </section>
  {/if}

  {#if preview.account_totals.length > 0}
    <section aria-label="would post">
      <h3>Would post</h3>
      <table>
        <tbody>
          {#each preview.account_totals as { account, amounts }, i (i)}
            <tr>
              <td><code>{account}</code></td>
              <td>
                <span class="amounts">
                  {#each amounts as amount, j (j)}
                    <Num money={amount} />
                  {:else}
                    <span class="muted">no net change</span>
                  {/each}
                </span>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>
  {/if}

  <Rows rows={preview.rows} {run} />

  {#if preview.other_diagnostics.length > 0}
    <section aria-label="other diagnostics">
      <h3>Other diagnostics</h3>
      <ul class="diagnostics">
        {#each preview.other_diagnostics as diagnostic, i (i)}
          <li>{diagnosticText(diagnostic)}</li>
        {/each}
      </ul>
    </section>
  {/if}

  <div class="footer">
    {#if skipLine !== null}
      <p class="warn">{skipLine}</p>
    {/if}
    <div class="actions">
      <button
        type="button"
        class="primary"
        data-testid="import-commit"
        disabled={label === null || busy}
        onclick={() => run.commit()}
      >
        {run.state.kind === 'committing' ? 'Committing…' : (label ?? 'Nothing to import')}
      </button>
      <button
        type="button"
        class="repreview"
        data-testid="import-repreview"
        disabled={busy}
        onclick={repreview}
      >
        Re-preview
      </button>
    </div>
  </div>
</div>

<style lang="scss">
@use 'import';
@use 'mixins/focus';

.panel { @include import.panel; }
.summary { @include import.summary; }
.muted { @include import.muted; }
.warn { @include import.warn; }

.warnings {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
}

section { @include import.block; }
h3 { @include import.block-title; }
ul { @include import.list; }
ul.diagnostics { @include import.caption-list; }
code { font-family: var(--bc-font-mono); }
table { border-collapse: collapse; }
td { @include import.cell; }

.amounts {
  display: inline-flex;
  gap: var(--bc-space-3);
}

.footer {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-2);
}

.actions { @include import.actions; }
.repreview { @include import.button; }

.primary {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
  padding: var(--bc-space-1) var(--bc-space-4);
  border: 1px solid var(--bc-accent);
  border-radius: var(--bc-radius-control);
  background: var(--bc-accent);
  color: var(--bc-surface);
  cursor: pointer;

  &:disabled {
    background: var(--bc-surface-alt);
    border-color: var(--bc-border);
    color: var(--bc-ink-dim);
    cursor: not-allowed;
  }

  &:focus-visible { @include focus.focus-ring; }
}
</style>
