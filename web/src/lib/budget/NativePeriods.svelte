<script lang="ts">
import NativePeriodList from './NativePeriodList.svelte';
import { nativePeriods } from './requests.svelte.ts';

/** Loads the budget's own periods inside the window shown, and lists them. */
const { budgetId, depth }: { budgetId: string; depth: number } = $props();

const periods = nativePeriods(() => budgetId);
</script>

<NativePeriodList {periods} {depth} />
