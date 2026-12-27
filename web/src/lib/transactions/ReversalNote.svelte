<script lang="ts">
import { onDestroy } from 'svelte';
import { call } from '#lib/api/generated/contract.ts';
import { ownerTarget } from '#lib/import/model.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { goto } from '$app/navigation';

/** Says which transaction a reversal reverses. The link opens that one's register. */
const { original }: { original: string } = $props();

const toasts = useToasts();
let missing = $state(false);
let mounted = true;
onDestroy(() => (mounted = false));

async function open() {
  const account = await call('get_transaction', { id: original }).then(
    ({ value }) => value.postings[0]?.account.id,
    asApiError,
  );
  if (!mounted) return;
  const target = ownerTarget(account);
  if (target.kind === 'register') void goto(target.href);
  else if (target.kind === 'not_found') missing = true;
  else toasts.push('error', target.message);
}
</script>

<p data-testid="reversal-of">
  Reversal of
  <button
    type="button"
    title={`Opens ${original}. A reversal follows its original; edit the original instead.`}
    onclick={open}
  >
    {missing ? 'original not found' : 'the original'}
  </button
  >. Its amounts, date, tags and fields follow the original.
</p>

<style lang="scss">
@use 'mixins/focus';

p {
  margin: 0;
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-soft);
}

button {
  padding: 0;
  border: none;
  background: none;
  color: var(--bc-accent);
  font: inherit;
  text-decoration: underline;
  cursor: pointer;

  &:focus-visible { @include focus.focus-ring(2px); }
}
</style>
