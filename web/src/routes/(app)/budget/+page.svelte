<script lang="ts">
import Budget from '#lib/budget/Budget.svelte';
import { budgetOverview } from '#lib/budget/requests.svelte.ts';
import { BudgetView, provideBudgetView } from '#lib/budget/view.svelte.ts';
import { useFilter } from '#lib/stores/filter.svelte.ts';

provideBudgetView(new BudgetView());

const filter = useFilter();
const overview = budgetOverview();
</script>

<Budget {overview} query={filter.filter.query ?? ''} />
