<script lang="ts">
import type { BudgetTreeNode } from '#lib/api/generated/contract.ts';
import { allAccounts } from '#lib/requests.svelte.ts';
import BudgetTransactions from './BudgetTransactions.svelte';
import RevisionTimeline from './RevisionTimeline.svelte';
import { rowTransactions } from './requests.svelte.ts';
import { useBudgetView } from './view.svelte.ts';

interface Props {
  node: BudgetTreeNode;
  /** Heads the transactions. */
  title: string;
}

/** What is behind one row of the tree. Only a budget has revisions and actions. */
const { node, title }: Props = $props();

const view = useBudgetView();
const transactions = rowTransactions(() => node.id);
const accounts = allAccounts();
</script>

<section class={{ split: node.kind === 'budget' }} aria-label="budget detail">
  {#if node.kind === 'budget'}
    <RevisionTimeline {node} />
  {/if}
  <BudgetTransactions {title} {transactions} nodes={accounts.value ?? []} start={view.start} />
</section>

<style lang="scss">
@use 'tokens/breakpoints' as bp;

section {
  min-height: 120px;
  border-left: 3px solid var(--bc-border);
  border-bottom: 1px solid var(--bc-border);
  background: var(--bc-surface);
}

.split {
  display: grid;
  grid-template-columns: 320px minmax(0, 1fr);

  @media (max-width: #{bp.$bp-md - 1px}) {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
