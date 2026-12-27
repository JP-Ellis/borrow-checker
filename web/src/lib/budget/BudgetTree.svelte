<script lang="ts">
import type { BudgetTreeNode, DecimalString } from '#lib/api/generated/contract.ts';
import BudgetRow from './BudgetRow.svelte';

interface Props {
  /** The type roots. */
  nodes: readonly BudgetTreeNode[];
  /** The fraction of the window that has passed; `null` before it starts. */
  elapsed: DecimalString | null;
}

const { nodes, elapsed }: Props = $props();
</script>

<section aria-label="budget tree">
  <div class="headings">
    <span>ACCOUNT</span>
    <span class="progress">PROGRESS</span>
    <span class="figure">ACTUAL</span>
    <span class="figure">TARGET</span>
  </div>
  {#each nodes as node (node.id)}
    <BudgetRow {node} depth={0} parent={null} {elapsed} />
  {/each}
</section>

<style lang="scss">
@use 'tokens/breakpoints' as bp;
@use 'columns';

.headings {
  @include columns.columns;

  padding: var(--bc-space-1) var(--bc-space-4);
  background: var(--bc-surface);
  border-bottom: 2px solid var(--bc-border);
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-mute);
  letter-spacing: 0.05em;
}

/* On a phone the bar sits under each row. */
.progress {
  @media (max-width: #{bp.$bp-md - 1px}) {
    display: none;
  }
}

.figure { text-align: right; }
</style>
