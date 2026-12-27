<script lang="ts">
import { onDestroy } from 'svelte';
import { call } from '#lib/api/generated/contract.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { goto } from '$app/navigation';
import { ownerTarget } from './model.ts';

/** Opens the register of the first account that transaction `owner` posts to. */
const { owner }: { owner: string } = $props();

const toasts = useToasts();
let missing = $state(false);

let mounted = true;
onDestroy(() => {
  mounted = false;
});

async function open() {
  const account = await call('get_transaction', { id: owner }).then(
    ({ value }) => value.postings[0]?.account.id,
    asApiError,
  );
  // The user has left, or picked another profile.
  if (!mounted) return;
  const target = ownerTarget(account);
  if (target.kind === 'register') void goto(target.href);
  else if (target.kind === 'not_found') missing = true;
  else toasts.push('error', target.message);
}
</script>

<button type="button" title={`transaction ${owner}`} onclick={open}>
  {missing ? 'owner not found' : 'owner'}
</button>

<style lang="scss">
@use 'import';

button { @include import.link-button; }
</style>
