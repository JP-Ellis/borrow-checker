<script lang="ts">
import type { Transaction } from '#lib/api/generated/contract.ts';
import AuditTrail from './AuditTrail.svelte';
import { isTyping } from './keys.ts';
import ReversalNote from './ReversalNote.svelte';
import StoredPostings from './StoredPostings.svelte';

/** What an expanded row shows. `a` shows and hides the audit trail. */
const { transaction }: { transaction: Transaction } = $props();

let audit = $state(false);

function onkeydown(event: KeyboardEvent) {
  if (isTyping(event) || event.ctrlKey || event.metaKey || event.altKey) return;
  if (event.key !== 'a') return;
  audit = !audit;
  event.preventDefault();
}
</script>

<!-- A click on its text focuses it, so the keys reach it. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="detail" aria-label="transaction details" tabindex="-1" {onkeydown}>
  {#if transaction.reverses !== null}
    <ReversalNote original={transaction.reverses} />
  {/if}
  {#if transaction.description !== ''}
    <p>{transaction.description}</p>
  {/if}
  <StoredPostings postings={transaction.postings} />
  {#if audit}
    <AuditTrail id={transaction.id} />
  {/if}
</section>

<style lang="scss">
.detail {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-5);
  padding: var(--bc-space-6) var(--bc-space-7);
  border-bottom: 1px solid var(--bc-border);
  outline: none;
  background: var(--bc-surface);
  font-size: var(--bc-text-body);
}

p {
  margin: 0;
  color: var(--bc-ink-soft);
}
</style>
