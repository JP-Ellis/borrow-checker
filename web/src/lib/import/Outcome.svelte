<script lang="ts">
import type { ImportResult, Warning } from '#lib/api/generated/contract.ts';
import BalanceChecks from './BalanceChecks.svelte';
import { historyHref } from './links.ts';
import {
  countsLine,
  declaredLine,
  failedSources,
  legsSkipped,
  rejectedLine,
  TAG_HINT,
} from './model.ts';

interface Props {
  result: ImportResult;
  /** The warnings the commit raised. */
  warnings: readonly Warning[];
  ondismiss: () => void;
}

/** What a commit did. An empty list renders nothing. */
const { result, warnings, ondismiss }: Props = $props();

const failed = $derived(failedSources(result.sources));
const rejected = $derived(rejectedLine(result.skipped_rejected));
const counts = $derived(
  countsLine({
    created: result.new_transactions,
    attached: result.attached_postings,
    declared: result.declared.length,
    skipped: result.skipped_postings,
  }),
);
</script>

{#snippet named(noun: string, items: readonly string[])}
  {#if items.length > 0}
    <ul>
      {#each items as item, i (i)}
        <li>{noun} <code>{item}</code></li>
      {/each}
    </ul>
  {/if}
{/snippet}

<div class="panel" data-testid="import-outcome" role="status" aria-live="polite">
  {#if failed.length > 0}
    <ul data-testid="import-outcome-failed-files">
      {#each failed as { source, reason }, i (i)}
        <li class="warn">
          File <code>{source}</code> was not imported: {reason}. Fix it, then import again.
        </li>
      {/each}
    </ul>
  {/if}
  {#each warnings as { message }, i (i)}
    <p class="warn">{message}</p>
  {/each}
  <BalanceChecks checks={result.balance_checks} />
  <p class="summary">{counts}</p>
  {#if result.skips_by_cause.length > 0}
    <ul>
      {#each result.skips_by_cause as { cause, postings }, i (i)}
        <li>{cause}: {legsSkipped(postings)}</li>
      {/each}
    </ul>
  {/if}
  {#if rejected !== null}
    <p class="muted" data-testid="import-outcome-rejected">{rejected}</p>
  {/if}
  {@render named('Unresolved account', result.unresolved_accounts)}
  {@render named('Unregistered commodity', result.unresolved_commodities)}
  {@render named('Created tag', result.created_tags)}
  {#if result.created_tags.length > 0}
    <p class="muted">{TAG_HINT}</p>
  {/if}
  {@render named('Created account', result.created_accounts)}
  {#if result.declared.length > 0}
    <ul data-testid="import-outcome-declared">
      {#each result.declared as declared, i (i)}
        <li>{declaredLine(declared)}</li>
      {/each}
    </ul>
  {/if}
  {#if result.snapshot === null}
    <p class="muted">No snapshot was taken.</p>
  {:else}
    <p class="muted">Pre-import snapshot: <code>{result.snapshot}</code></p>
  {/if}
  <div class="actions">
    <a href={historyHref(result.batch_id, false)} data-testid="import-view-history"
      >View in history</a
    >
    <button type="button" data-testid="import-outcome-dismiss" onclick={ondismiss}>Dismiss</button>
  </div>
</div>

<style lang="scss">
@use 'import';

.panel { @include import.panel; }
ul { @include import.list; }
.warn { @include import.warn; }
.summary { @include import.summary; }
.muted { @include import.muted; }
.actions { @include import.actions; }
button { @include import.button; }
code { font-family: var(--bc-font-mono); }
a { color: var(--bc-accent); }
</style>
