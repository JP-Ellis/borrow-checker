<script lang="ts">
import type { AccountNode, Posting, RegisterRow } from '#lib/api/generated/contract.ts';
import BalanceCell, { type Balance } from '#lib/components/BalanceCell.svelte';
import Num from '#lib/components/Num.svelte';
import TagToken from '#lib/components/TagToken.svelte';
import { displayMetaFor } from '#lib/display-meta.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { quoteText } from '#lib/wasm.ts';
import { SPLIT_LABEL } from './category.ts';
import type { Saved } from './editor.svelte.ts';
import { dateText, rowView } from './row-view.ts';
import type { SaveWarning } from './save-text.ts';
import TransactionDetail from './TransactionDetail.svelte';

interface Props {
  /** The transaction and the figures it leads with, replaced together. */
  row: Pick<RegisterRow, 'transaction' | 'headline' | 'headline_price' | 'matched_postings'>;
  /** Every account, for the editor. */
  nodes: readonly AccountNode[];
  /** Picks the view's own postings, which the category leaves out. */
  isFocal: (posting: Posting) => boolean;
  /** Whether the figures it leads with take the text's colour and no plus. */
  plain?: boolean;
  /** The balance column's figure, or `null` for a dash. Leave it out for no column. */
  balance?: Balance | null;
  /** The year the view makes plain, which its dates leave out. */
  year: string | null;
  /** Whether the keyboard cursor is on the row. */
  selected: boolean;
  expanded: boolean;
  ontoggle: () => void;
  /** Runs after each save, even one that the row closed on. */
  onsaved?: (saved: Saved) => void;
  /** What a save made elsewhere raised, for the editor to show. */
  warnings?: readonly SaveWarning[];
}

/**
 * One transaction of a list, and below it the editor while `expanded`. The
 * list is a `txlist` size container and sets `--bc-date-col`.
 */
const {
  row,
  nodes,
  isFocal,
  plain = false,
  balance,
  year,
  selected,
  expanded,
  ontoggle,
  onsaved,
  warnings,
}: Props = $props();

const currencies = useCurrencies();
const transaction = $derived(row.transaction);
const view = $derived(rowView(transaction, isFocal));
const allTags = $derived(view.tags.join(', '));
const price = $derived.by(() => {
  const quote = row.headline_price;
  if (quote === null) return null;
  const { currency_code } = 'per_unit' in quote ? quote.per_unit : quote.total;
  return quoteText(quote, displayMetaFor(currency_code, currencies.list));
});

function onkeydown(event: KeyboardEvent) {
  if (event.key !== ' ' && event.key !== 'Enter') return;
  event.preventDefault();
  ontoggle();
}
</script>

<!-- biome-ignore lint/a11y/useSemanticElements: a button element cannot hold these blocks -->
<div
  class={[
    'row',
    selected && 'row_selected',
    expanded && 'row_expanded',
    balance !== undefined && 'row_with_balance',
  ]}
  role="button"
  tabindex="0"
  aria-expanded={expanded}
  data-tx-id={transaction.id}
  onclick={ontoggle}
  {onkeydown}
>
  <span class="date">{dateText(transaction.date, year)}</span>
  <div class="payee_cell">
    <span class="avatar" aria-hidden="true">{view.initial}</span>
    <span class={['payee', view.unnamed && 'name_dim']}>{view.name}</span>
    {#if transaction.reconciliation === 'Flagged'}
      <span class="glyph_flag" role="img" aria-label="flagged" title="flagged">⚑</span>
    {:else if transaction.reconciliation === 'Unreconciled'}
      <span class="glyph_unrec" role="img" aria-label="unreconciled" title="unreconciled">○</span>
    {/if}
    <div class="inline_tags">
      {#if view.tags[0] !== undefined}
        <span class="tag_first"><TagToken label={view.tags[0]} /></span>
        {#if view.tags.length > 1}
          <span class="tag_more" title={allTags}>+{view.tags.length - 1}</span>
        {/if}
        <span class="tag_count" title={allTags}>+{view.tags.length}</span>
      {/if}
    </div>
  </div>
  <div class="tags_cell">
    {#each view.tags as tag (tag)}
      <TagToken label={tag} />
    {/each}
  </div>
  <span
    class={['category', view.category === SPLIT_LABEL && 'category_split']}
    title={view.category}
  >
    {view.category}
  </span>
  <span class="amount">
    <span class="amt_stack">
      {#each row.headline as money (money.currency_code)}
        <Num {money} {plain} />
      {:else}
        <span class="amt_none">—</span>
      {/each}
      {#if price !== null || view.split !== null || !transaction.balanced}
        <span class="amt_sub">
          {price}
          {#if view.split !== null}
            <span class="pill_split">split · {view.split}</span>
          {/if}
          {#if !transaction.balanced}
            <span class="pill_unbalanced">⚠ unbalanced</span>
          {/if}
        </span>
      {/if}
    </span>
  </span>
  {#if balance !== undefined}
    <span class="balance_col"><BalanceCell {balance} /></span>
  {/if}
  <span class="chevron" aria-hidden="true">{expanded ? '↓' : '›'}</span>
</div>
{#if expanded}
  <TransactionDetail {transaction} {nodes} matched={row.matched_postings} {onsaved} {warnings} />
{/if}

<style lang="scss">
.row {
  display: grid;
  grid-template-areas:
    'payee payee amount  chevron'
    'date  tags  balance .';
  grid-template-columns: auto minmax(0, 1fr) 110px 20px;
  grid-template-rows: auto auto;
  gap: var(--bc-space-2) var(--bc-space-3);
  padding: var(--bc-space-3) var(--bc-space-7);
  border-bottom: 1px solid var(--bc-border);
  align-items: center;
  cursor: pointer;
  transition: background var(--bc-duration-fast) var(--bc-ease-out);

  &:hover { background: var(--bc-surface-alt); }
}

.row_selected { background: var(--bc-surface-alt); }
.row_expanded { background: var(--bc-accent-soft); }

.date {
  display: block;
  grid-area: date;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  font-variant-numeric: tabular-nums;
  color: var(--bc-ink-dim);
}

.payee_cell {
  display: flex;
  align-items: center;
  gap: var(--bc-space-2);
  overflow: hidden;
  min-width: 0;
  grid-area: payee;
}

/* Tags inside payee_cell, from 420px: `tag_count` alone (the total) up to
   559px, then `tag_first` and the `+N` chip `tag_more`. Below 420px the
   `tags_cell` on line 2 carries them instead. */
.inline_tags {
  display: none;
  align-items: center;
  gap: var(--bc-space-2);
  min-width: 0;
}

.tag_first {
  display: flex;
  min-width: 0;
  max-width: 16ch;
  overflow: hidden;
}

.tag_first > :global(span) {
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tag_more,
.tag_count {
  flex-shrink: 0;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  padding: 0 var(--bc-space-1);
  border-radius: var(--bc-radius-pill);
  border: 1px solid var(--bc-border);
  color: var(--bc-ink-mute);
}

.tag_count { display: none; }

/* Tags cell on the second line: shown below 420px only. */
.tags_cell {
  grid-area: tags;
  display: flex;
  align-items: center;
  gap: var(--bc-space-2);
  flex-wrap: wrap;
  min-width: 0;
}

.avatar {
  width: 20px;   /* avatar circle: between --bc-space-9 (28px) and --bc-space-8 (22px) */
  height: 20px;
  border-radius: 50%;
  background: var(--bc-surface-accent);
  border: 1px solid var(--bc-border-strong);
  display: flex;
  align-items: center;
  justify-content: center;
  font-family: var(--bc-font-sans);
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-mute);
  flex-shrink: 0;
}

.payee {
  font-family: var(--bc-font-sans);
  font-size: var(--bc-text-body);
  color: var(--bc-ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 12ch;
  flex: 1 1 auto;
}

.category {
  display: none;
  font-family: var(--bc-font-sans);
  font-size: var(--bc-text-caption);
  color: var(--bc-good);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.category_split {
  color: var(--bc-ink-mute);
  font-style: italic;
}

.amount {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.012em;
  text-align: right;
  grid-area: amount;
  align-self: center;
}

.amt_none,
.amt_stack > :global(.neutral) { color: var(--bc-ink-mute); }

.balance_col {
  display: flex;
  justify-content: flex-end;
  gap: var(--bc-space-1);
  min-width: 0;
  align-self: stretch;
  grid-area: balance;

  &::before {
    content: 'bal';
    color: var(--bc-ink-dim);
    font-size: var(--bc-text-eyebrow);
  }
}

/* The register marks itself data-balance='hidden' when the balance mode is
   off; the cell goes with it at every tier. */
:global([data-balance='hidden']) .balance_col { display: none; }

/* Two-line amount cell: the headline on top, the price annotation and the
   split / unbalanced pills beneath in the muted mono caption style. */
.amt_stack {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  line-height: 1.2;
}

.amt_sub {
  display: flex;
  align-items: center;
  gap: var(--bc-space-1);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  font-variant-numeric: tabular-nums;
  color: var(--bc-ink-dim);
  white-space: nowrap;
}

.chevron {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-dim);
  text-align: center;
  grid-area: chevron;
  align-self: center;
}

/* MARK: Tiers
   Widths are the `txlist` container's, declared by each list that renders
   rows. Below 420 the row stacks: line 1 payee · amount · chevron, line 2
   date · tags · balance. */

@container txlist (min-width: 420px) {
  .row,
  .row_with_balance {
    grid-template-areas: none;
    grid-template-columns: var(--bc-date-col, 40px) minmax(0, 1fr) 110px 20px;
    grid-template-rows: auto;
  }

  .date,
  .payee_cell,
  .tags_cell,
  .amount,
  .chevron,
  .balance_col {
    grid-area: auto;
    align-self: auto;
  }

  .tags_cell { display: none; }

  .balance_col {
    display: none;

    &::before { content: none; }
  }

  .inline_tags { display: flex; }
  .tag_first,
  .tag_more { display: none; }
  .tag_count { display: inline-block; }
}

@container txlist (min-width: 560px) {
  .tag_first { display: flex; }
  .tag_more { display: inline-block; }
  .tag_count { display: none; }

  .row_with_balance {
    grid-template-columns: var(--bc-date-col, 40px) minmax(0, 1fr) 110px 150px 20px;
  }
  .row_with_balance .balance_col { display: block; }

  :global([data-balance='hidden']) .row_with_balance {
    grid-template-columns: var(--bc-date-col, 40px) minmax(0, 1fr) 110px 20px;
  }
  :global([data-balance='hidden']) .row_with_balance .balance_col { display: none; }
}

@container txlist (min-width: 760px) {
  .row {
    grid-template-columns: var(--bc-date-col, 40px) 2fr 1fr 110px 20px;
  }
  .row_with_balance {
    grid-template-columns: var(--bc-date-col, 40px) 2fr 1fr 110px 150px 20px;
  }
  :global([data-balance='hidden']) .row_with_balance {
    grid-template-columns: var(--bc-date-col, 40px) 2fr 1fr 110px 20px;
  }
  .category { display: block; }
}

/* MARK: Badges & glyphs */

.name_dim {
  color: var(--bc-ink-mute);
  font-style: italic;
  /* The slant overhangs the last glyph's box; keep it inside the clip. */
  padding-inline-end: 0.2em;
}

.glyph_flag {
  color: var(--bc-warn);
  margin-left: var(--bc-space-1);
}

.glyph_unrec {
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-dim);
  margin-left: var(--bc-space-1);
}

.pill_split {
  font-size: var(--bc-text-eyebrow);
  padding: 0 var(--bc-space-1);
  border-radius: var(--bc-radius-pill);
  border: 1px solid var(--bc-border);
  color: var(--bc-ink-mute);
}

.pill_unbalanced {
  font-size: var(--bc-text-eyebrow);
  padding: 0 var(--bc-space-1);
  border-radius: var(--bc-radius-pill);
  background: color-mix(in srgb, var(--bc-warn) 14%, transparent);
  color: var(--bc-warn);
}
</style>
