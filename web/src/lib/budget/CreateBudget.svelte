<script lang="ts">
import NewBudget from './NewBudget.svelte';
import { allAccounts, allTags } from './requests.svelte.ts';
import { budgetWrite } from './write.svelte.ts';

/** Loads what the new-budget form offers, and shows the form. */
const { onclose }: { onclose: () => void } = $props();

const accounts = allAccounts();
const tags = allTags();
const write = budgetWrite();
</script>

<NewBudget {accounts} tags={tags.value ?? []} {write} {onclose} />
