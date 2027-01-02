<script lang="ts">
import { allAccounts, allTags } from '#lib/requests.svelte.ts';
import NewBudget from './NewBudget.svelte';
import { budgetWrite } from './write.svelte.ts';

/** Loads what the new-budget form offers, and shows the form. */
const { onclose }: { onclose: () => void } = $props();

const accounts = allAccounts();
const tags = allTags();
const write = budgetWrite();
</script>

<NewBudget {accounts} tags={tags.value ?? []} {write} {onclose} />
