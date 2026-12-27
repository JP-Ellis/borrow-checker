<script lang="ts">
import type { BudgetTreeNode, DecimalString } from '#lib/api/generated/contract.ts';
import StatusPill from '#lib/components/StatusPill.svelte';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { formatPercent } from '#lib/wasm.ts';
import BudgetDetail from './BudgetDetail.svelte';
import BudgetRow from './BudgetRow.svelte';
import { paceAt, segments, TARGET_AT } from './bar.ts';
import NativePeriods from './NativePeriods.svelte';
import {
  INTENT_GLYPHS,
  leftoverTitle,
  moneyText,
  type ParentRow,
  tagChip,
  unvaluedLabel,
  verdictColour,
} from './text.ts';
import { useBudgetView } from './view.svelte.ts';

interface Props {
  node: BudgetTreeNode;
  /** 0 for a type root. */
  depth: number;
  /** The row above, or `null` for a type root. */
  parent: ParentRow | null;
  /** The fraction of the window that has passed; `null` before it starts. */
  elapsed: DecimalString | null;
}

/**
 * One row of the budget tree, its detail while that is open, and the rows
 * below it unless they are folded away.
 */
const { node, depth, parent, elapsed }: Props = $props();

const view = useBudgetView();
const currencies = useCurrencies();

let open = $state(true);
let showsPeriods = $state(false);

const chip = $derived(tagChip(node, parent));
const colour = $derived(verdictColour(node.verdict));
const title = $derived(leftoverTitle(node.kind, parent?.label ?? ''));

/** An account has no detail, so a press on its row does what the arrow does. */
const hasDetail = $derived(node.kind !== 'account');
const detailed = $derived(hasDetail && view.open === node.id);
const press = $derived.by(() => {
  if (hasDetail) return () => view.toggle(node.id);
  return node.children.length > 0 ? toggle : undefined;
});

// Unbudgeted spend has no target of its own.
const bar = $derived(
  segments(node, node.kind === 'unbudgeted' ? (parent?.target ?? null) : node.target),
);
const pace = $derived(paceAt(elapsed));

/** Each amount of the actual, or the one text that stands for it. */
const actual = $derived.by((): readonly string[] => {
  if (view.percentages) return [formatPercent(node.ratio)];
  if (node.actual === null) return [node.mixed ? 'mixed' : '–'];
  return node.actual.map((amount) => moneyText(amount, currencies.list));
});

const target = $derived.by((): string | null => {
  if (node.kind === 'unbudgeted') return null;
  if (node.target === null) return node.mixed ? 'mixed' : null;
  const glyph = node.intent === null ? '' : INTENT_GLYPHS[node.intent];
  return `${glyph}${moneyText(node.target, currencies.list)}`;
});
const expression = $derived(
  node.kind === 'unbudgeted' || (node.target === null && node.mixed) ? null : node.target_expr,
);

const warnings = $derived(
  [
    unvaluedLabel(node.unvalued),
    node.double_counted && 'double-counted',
    node.over_allocated && 'over-allocated',
    node.sign_flip && 'sign flip',
  ].filter((label) => typeof label === 'string'),
);

function toggle(event: Event) {
  // The row's own press would undo it.
  event.stopPropagation();
  open = !open;
}
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<!-- biome-ignore lint/a11y/noStaticElementInteractions: the name or arrow button does the same -->
<!-- biome-ignore lint/a11y/useKeyWithClickEvents: the name or arrow button takes the keys -->
<div
  class={[
    'row',
    depth === 0 && 'root',
    (node.kind === 'unallocated' || node.kind === 'unbudgeted') && 'leftover',
    press && 'presses',
    detailed && 'detailed',
  ]}
  style:--depth={depth}
  {title}
  onclick={press}
>
  <span class="account">
    {#if node.children.length > 0}
      <button
        type="button"
        class="arrow"
        aria-expanded={open}
        aria-label={`toggle ${node.label}`}
        onclick={toggle}
      >
        {open ? '▾' : '▶'}
      </button>
    {/if}
    {#if !open && node.worst_descendant !== null}
      <span class="dot" style:background={verdictColour(node.worst_descendant)}></span>
    {/if}
    {#if hasDetail}
      <!-- The row takes the click. -->
      <button type="button" class="clip name" aria-expanded={detailed}>{@render name()}</button>
    {:else}
      <span class="clip">{@render name()}</span>
    {/if}
    {#if node.has_mixed_period}
      <button
        type="button"
        class="native"
        aria-expanded={showsPeriods}
        onclick={(event) => {
          event.stopPropagation();
          showsPeriods = !showsPeriods;
        }}
      >
        {node.native_period_label} {showsPeriods ? '▾' : '▸'}
      </button>
    {/if}
  </span>

  <div class="bar" style:--colour={colour}>
    <div class="parts">
      <div class="claimed" style:width={`${bar.claimed}%`}></div>
      <div
        class="unallocated"
        style:left={`${bar.claimed}%`}
        style:width={`${bar.unallocated}%`}
      ></div>
      <div
        class="unbudgeted"
        style:left={`${bar.claimed + bar.unallocated}%`}
        style:width={`${bar.unbudgeted}%`}
      ></div>
      {#if bar.overflows}
        <div class="fade"></div>
      {/if}
    </div>
    <div class="target_mark" style:left={`${TARGET_AT}%`}></div>
    {#if pace !== null}
      <div class="pace" style:left={`${pace}%`}></div>
    {/if}
  </div>

  <!-- Several amounts wrap between one another, never inside one. -->
  <span class="figure actual" style:color={colour}
    >{#each actual as text, i (i)}
      {i > 0 ? ' · ' : ''}<span class="amount">{text}</span>
    {/each}</span
  >
  <span class="figure"
    >{target}{#if expression !== null}
      <span class="expression" title={expression}>ƒ</span>
    {/if}</span
  >

  {#if warnings.length > 0}
    <div class="warnings">
      {#each warnings as label (label)}
        <StatusPill {label} tone="warn" />
      {/each}
    </div>
  {/if}
</div>

{#if showsPeriods && node.has_mixed_period}
  <NativePeriods budgetId={node.id} {depth} />
{/if}

{#if detailed}
  <BudgetDetail {node} title={title ?? 'Transactions'} />
{/if}

{#if open}
  {#each node.children as child (child.id)}
    <BudgetRow node={child} depth={depth + 1} parent={node} {elapsed} />
  {/each}
{/if}

{#snippet name()}
  <span class={{ tag: chip !== null }}
    >{chip ?? (depth === 0 ? node.label.toUpperCase() : node.label)}</span
  >
{/snippet}

<style lang="scss">
@use 'mixins/focus';
@use 'tokens/breakpoints' as bp;
@use 'columns';

.row {
  @include columns.columns;

  align-items: center;
  padding: var(--bc-space-2) var(--bc-space-4) var(--bc-space-2)
    calc(var(--bc-space-8) + var(--depth) * var(--bc-space-4));
  border-bottom: 1px solid var(--bc-border);

  &:hover { background: var(--bc-surface-alt); }
}

.presses {
  cursor: pointer;
  user-select: none;
}

.root {
  background: var(--bc-surface);
  font-weight: 600;
}

.leftover {
  font-style: italic;
  color: var(--bc-ink-mute);
}

.detailed { background: var(--bc-surface-alt); }

/* MARK: Account */

.account {
  display: flex;
  align-items: center;
  gap: var(--bc-space-1);
  min-width: 0;
}

/* Clipping here leaves a tag inside it as wide as its text. */
.clip {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.name {
  padding: 0;
  border: none;
  background: none;
  font: inherit;
  color: inherit;
  text-align: left;
  cursor: pointer;

  &:focus-visible { @include focus.focus-ring; }
}

.tag {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-mute);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-tag);
  padding: 0 var(--bc-space-1);
}

.arrow {
  flex-shrink: 0;
  width: 1em;
  margin-right: var(--bc-space-1);
  padding: 0;
  border: none;
  background: none;
  font: inherit;
  color: var(--bc-ink-soft);
  cursor: pointer;

  &:focus-visible { @include focus.focus-ring; }
}

.dot {
  flex-shrink: 0;
  width: 6px;
  height: 6px;
  margin-right: var(--bc-space-1);
  border-radius: 50%;
}

.native {
  flex-shrink: 0;
  margin-left: var(--bc-space-2);
  padding: 0 var(--bc-space-1);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-tag);
  background: var(--bc-surface-alt);
  font: inherit;
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-mute);
  cursor: pointer;

  &[aria-expanded='true'] {
    border-color: var(--bc-accent);
    background: var(--bc-surface-accent);
    color: var(--bc-accent);
  }

  &:focus-visible { @include focus.focus-ring; }
}

/* MARK: Progress */

.bar {
  position: relative;
  height: 7px;
  background: var(--bc-surface-alt);
  border-radius: 3px;

  /* A thin strip that spans the row under its text. */
  @media (max-width: #{bp.$bp-md - 1px}) {
    grid-column: 1 / -1;
    grid-row: 2;
    height: 3px;
    margin-top: var(--bc-space-1);
  }
}

/* Clips the parts to the rounded track. The marks overhang it. */
.parts {
  position: absolute;
  inset: 0;
  border-radius: inherit;
  overflow: hidden;
}

.claimed,
.unallocated,
.unbudgeted {
  position: absolute;
  top: 0;
  bottom: 0;
}

@mixin hatched($colour) {
  background: repeating-linear-gradient(
    45deg,
    $colour 0 2px,
    color-mix(in srgb, $colour 35%, transparent) 2px 5px
  );
}

.claimed { left: 0; background: var(--colour); }
.unallocated { @include hatched(var(--colour)); }
.unbudgeted { @include hatched(var(--bc-ink-mute)); }

.fade {
  position: absolute;
  top: 0;
  bottom: 0;
  right: 0;
  width: 8px;
  background: linear-gradient(90deg, transparent, var(--bc-ink-mute));
}

.target_mark,
.pace {
  position: absolute;
  top: -2px;
  bottom: -2px;
  width: 1px;
}

.target_mark { background: var(--bc-ink-dim); }
.pace { background: var(--bc-accent); opacity: 0.7; }

/* MARK: Figures */

.figure {
  text-align: right;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.actual { white-space: normal; }
.amount { white-space: nowrap; }

.expression {
  margin-left: var(--bc-space-1);
  color: var(--bc-ink-mute);
  cursor: help;
}

.warnings {
  grid-column: 1 / -1;
  display: flex;
  gap: var(--bc-space-2);
  justify-self: start;
  margin-top: var(--bc-space-1);
}
</style>
