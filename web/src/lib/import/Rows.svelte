<script lang="ts">
import type { PreviewLeg, PreviewRow } from '#lib/api/generated/contract.ts';
import Num from '#lib/components/Num.svelte';
import StatusPill from '#lib/components/StatusPill.svelte';
import {
  FATES,
  fateCounts,
  fateOwner,
  fatePill,
  isBusy,
  legReleaseTarget,
  legSkipNote,
  PAGE,
  rowDiagnosticText,
  rowReleaseTarget,
  toggled,
  visibleRows,
} from './model.ts';
import OwnerButton from './OwnerButton.svelte';
import type { ImportRun } from './run.svelte.ts';

/** The parsed rows, filtered by a chip per fate and paged. */
const { rows, run }: { rows: readonly PreviewRow[]; run: ImportRun } = $props();

let limit = $state(PAGE);
const counts = $derived(fateCounts(rows));
const { shown, remaining } = $derived(visibleRows(rows, run.filter, limit));
</script>

{#snippet releaseButton(target: string | null)}
  {#if target !== null}
    <button
      type="button"
      class="release"
      title="You deleted this earlier. Allow the next import to bring it back."
      data-testid="import-release"
      disabled={isBusy(run.state)}
      onclick={() => run.release(target)}
    >
      {run.state.kind === 'releasing' ? 'releasing…' : 'allow re-import'}
    </button>
  {/if}
{/snippet}

{#snippet legItem(leg: PreviewLeg)}
  {const note = $derived(legSkipNote(leg.fate))}
  <li class={['leg', note !== null && 'skipped']}>
    <span class="account">{leg.account}</span>
    {#if leg.amount}
      <Num money={leg.amount} />
    {/if}
    {#if note !== null}
      <span class="cause">{note}</span>
    {/if}
    {@render releaseButton(legReleaseTarget(leg))}
  </li>
{/snippet}

<fieldset aria-label="filter rows by fate">
  {#each counts as [kind, count] (kind)}
    {const on = $derived(run.filter.has(kind))}
    <button
      type="button"
      class={['chip', { on }]}
      aria-pressed={on}
      data-testid={`import-fate-${kind}`}
      onclick={() => {
        run.filter = toggled(run.filter, kind);
        limit = PAGE;
      }}
    >
      {FATES[kind].label}
      {count}
    </button>
  {/each}
</fieldset>

<div class="wide">
  <table aria-label="parsed rows">
    <thead>
      <tr>
        <th>Date</th>
        <th>Description</th>
        <th>Legs</th>
        <th>Fate</th>
        <th>Location</th>
      </tr>
    </thead>
    <tbody>
      {#each shown as [index, row] (index)}
        {const { label, tone } = $derived(fatePill(row.fate))}
        {const owner = $derived(fateOwner(row.fate))}
        <tr class="row" data-fate={row.fate.kind}>
          <td class="date">{row.date}</td>
          <td>
            {row.description}{#if row.drift}
              <span class="drift" data-testid="import-row-drift" title={row.drift}
                >balance drift</span
              >
            {/if}
          </td>
          <td>
            <ul class="legs">
              {#each row.legs as leg, i (i)}
                {@render legItem(leg)}
              {/each}
            </ul>
          </td>
          <td>
            <StatusPill {label} {tone} />{#if owner !== null}
              <OwnerButton {owner} />
            {/if}{@render releaseButton(rowReleaseTarget(row.fate))}
          </td>
          <td class="location">{row.location}</td>
        </tr>
        {#if row.diagnostics.length > 0}
          <tr class="diagnostics">
            <td colspan="5">
              <ul>
                {#each row.diagnostics as diagnostic, i (i)}
                  <li>{rowDiagnosticText(diagnostic)}</li>
                {/each}
              </ul>
            </td>
          </tr>
        {/if}
      {/each}
    </tbody>
  </table>
</div>

{#if remaining > 0}
  <button type="button" class="more" data-testid="import-rows-more" onclick={() => (limit += PAGE)}>
    Show more ({remaining} hidden)
  </button>
{/if}

<style lang="scss">
@use 'import';
@use 'mixins/focus';

fieldset {
  margin: 0;
  padding: 0;
  border: none;
  display: flex;
  flex-wrap: wrap;
  gap: var(--bc-space-2);
}

.chip {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  padding: var(--bc-space-1) var(--bc-space-3);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-tag);
  background: var(--bc-surface);
  color: var(--bc-ink-mute);
  cursor: pointer;

  &:focus-visible { @include focus.focus-ring; }
}

.on {
  background: var(--bc-accent-soft);
  border-color: var(--bc-accent);
  color: var(--bc-ink);
}

.wide { @include import.wide; }
table {
  width: 100%;
  border-collapse: collapse;
  font-size: var(--bc-text-data);
}

th { @include import.header-cell; }
.row { border-block-start: 1px solid var(--bc-border); }
td { @include import.cell; }
td.date { @include import.date-cell; }

td.location {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-mute);
}

.legs {
  list-style: none;
  margin: 0;
  padding: 0;
}

.leg {
  display: flex;
  gap: var(--bc-space-2);
  align-items: baseline;
}

.account { font-family: var(--bc-font-mono); }

.skipped .account {
  text-decoration: line-through;
  color: var(--bc-ink-mute);
}

.cause {
  font-size: var(--bc-text-caption);
  color: var(--bc-warn);
}

.drift {
  margin-inline-start: var(--bc-space-2);
  font-size: var(--bc-text-caption);
  color: var(--bc-warn);
}

.release { @include import.link-button; }

.diagnostics {
  td { padding: 0 var(--bc-space-4) var(--bc-space-2); }
  ul { @include import.caption-list; }
}

.more {
  align-self: flex-start;
  font-family: var(--bc-font-mono);
  background: none;
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  padding: var(--bc-space-1) var(--bc-space-3);
  cursor: pointer;
}
</style>
