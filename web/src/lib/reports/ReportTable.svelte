<script lang="ts">
import type {
  ReportCell,
  ReportRow,
  ReportTable,
  ReportTone,
} from '#lib/api/generated/contract.ts';
import AccountPathLabel from '#lib/components/AccountPathLabel.svelte';
import AttentionMark from '#lib/components/AttentionMark.svelte';
import TagToken from '#lib/components/TagToken.svelte';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { cellIsNumeric, cellText, needsAttention } from './cell.ts';

interface Props {
  table: ReportTable;
  /** Runs with the key of the transaction group a row names. */
  ontarget: (key: string) => void;
}

/** A report's table. It scrolls sideways when it is wider than the page. */
const { table, ontarget }: Props = $props();

const currencies = useCurrencies();
/** Whether any row has a mark, which takes a column of its own. */
const marked = $derived(
  [...table.rows, table.footer].some((row) => row !== null && needsAttention(row.tone)),
);

let room = $state(0);
let width = $state(0);
/** What lets a keyboard scroll the table, while there is anything to scroll. */
const scroller = $derived(
  width > room
    ? ({ role: 'region', tabindex: 0, 'aria-label': table.title ?? 'report table' } as const)
    : {},
);
</script>

{#snippet content(cell: ReportCell, tone: ReportTone)}
  {#if cell !== 'empty' && 'account' in cell}
    <AccountPathLabel path={cell.account} query="" tinted={tone !== 'neutral'} />
  {:else if cell !== 'empty' && 'tag' in cell}
    <TagToken label={cell.tag} />
  {:else}
    {cellText(cell, currencies.list)}
  {/if}
{/snippet}

{#snippet line({ cells, tone, target }: ReportRow)}
  <tr class={tone}>
    {#each cells as cell, i (i)}
      {const shape = $derived({
        end: table.columns[i]?.align === 'end' || cellIsNumeric(cell),
        date: cell !== 'empty' && 'date' in cell,
      })}
      {#if i > 0}
        <td class={shape}>{@render content(cell, tone)}</td>
      {:else}
        <th scope="row" class={shape}>
          {#if target === null}
            {@render content(cell, tone)}
          {:else}
            <button
              type="button"
              class={{ boxed: cell !== 'empty' && 'tag' in cell }}
              onclick={() => ontarget(target)}
            >
              {#if cellText(cell, currencies.list).trim() === ''}
                —
              {:else}
                {@render content(cell, tone)}
              {/if}
            </button>
          {/if}
        </th>
      {/if}
    {/each}
    {#if marked}
      <td class="mark">
        {#if needsAttention(tone)}
          <AttentionMark />
        {/if}
      </td>
    {/if}
  </tr>
{/snippet}

<div class="wide" bind:clientWidth={room} {...scroller}>
  <table bind:offsetWidth={width}>
    {#if table.title !== null}
      <caption>
        {table.title}
      </caption>
    {/if}
    <thead>
      <tr>
        {#each table.columns as { label, align }, i (i)}
          <th scope="col" class={{ end: align === 'end' }}>{label}</th>
        {/each}
        {#if marked}
          <td class="mark"></td>
        {/if}
      </tr>
    </thead>
    <tbody>
      {#each table.rows as row, i (i)}
        {@render line(row)}
      {/each}
    </tbody>
    {#if table.footer !== null}
      <tfoot>
        {@render line(table.footer)}
      </tfoot>
    {/if}
  </table>
</div>

<style lang="scss">
@use 'mixins/focus';

/* Scrolls the table in place of the whole page. */
.wide {
  overflow-x: auto;
  contain: inline-size;

  &:focus-visible { @include focus.focus-ring(-2px); }
}

table {
  width: 100%;
  border-collapse: collapse;
  border: 1px solid var(--bc-border);
  font-size: var(--bc-text-data);
  color: var(--bc-ink);
}

caption {
  padding-block-end: var(--bc-space-3);
  font-size: var(--bc-text-label);
  font-weight: 600;
  text-align: start;
}

tr {
  background: var(--bc-surface);
  border-block-start: 1px solid var(--bc-border);
}

.good { color: var(--bc-good); }
.warn { color: var(--bc-warn); }
.bad { color: var(--bc-bad); }

th,
td {
  padding: var(--bc-space-2) var(--bc-space-4);
  text-align: start;
  vertical-align: top;
}

th { font-weight: inherit; }

thead th {
  font-size: var(--bc-text-caption);
  font-weight: 500;
  color: var(--bc-ink-soft);
}

.end {
  font-family: var(--bc-font-mono);
  font-variant-numeric: tabular-nums;
  text-align: end;
  white-space: nowrap;
}

.date { white-space: nowrap; }
tfoot { font-weight: 600; }

/* Stays in view while the figures scroll beneath it. The line shows where they
   are cut off. */
.mark {
  position: sticky;
  inset-inline-end: 0;
  width: 0;
  background: var(--bc-surface);
  box-shadow: inset 1px 0 0 var(--bc-border);
}

button {
  background: none;
  border: none;
  color: var(--bc-accent);
  text-align: start;
  text-decoration: underline;
  text-underline-offset: 2px;
  cursor: pointer;

  tr:not(.neutral) & { color: inherit; }

  &:focus-visible { @include focus.focus-ring(2px); }
}

/* An underline does not reach into the box of a tag. */
.boxed {
  padding-block-end: 1px;
  border-block-end: 1px solid currentcolor;
}
</style>
