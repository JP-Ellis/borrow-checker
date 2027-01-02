<script lang="ts">
import type { BudgetTreeNode } from '#lib/api/generated/contract.ts';
import { allTags } from '#lib/requests.svelte.ts';
import BudgetRevisions from './BudgetRevisions.svelte';
import { budgetRevisions } from './requests.svelte.ts';
import { useBudgetView } from './view.svelte.ts';
import { budgetWrite } from './write.svelte.ts';

/** Loads the budget's revisions, and runs its writes. */
const { node }: { node: BudgetTreeNode } = $props();

const view = useBudgetView();
const revisions = budgetRevisions(() => node.id);
const tags = allTags();
const write = budgetWrite();
</script>

<BudgetRevisions
  budget={node}
  {revisions}
  tags={tags.value ?? []}
  {write}
  onarchived={() => (view.open = null)}
/>
