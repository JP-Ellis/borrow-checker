<script lang="ts">
import { onDestroy } from 'svelte';
import { onAnswered, onSignedOut } from '#lib/api/generated/contract.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import { me } from './client.ts';

/**
 * Says that the sign-in has expired, until a request succeeds again. The link
 * opens a new tab, so this one keeps its unsaved edits.
 */
const { returnTo }: { returnTo: string } = $props();

let expired = $state(false);
/** Whether the server signs people in. A 401 means something else if not. */
let signsIn = $state<boolean>();
let asking = false;

async function ask(): Promise<void> {
  asking = true;
  try {
    signsIn = (await me()).enabled;
  } catch (cause) {
    // This server refuses the request only when it has sign-in.
    if (asApiError(cause).error.kind === 'signed_out') signsIn = true;
  } finally {
    asking = false;
  }
}

const stopSignedOut = onSignedOut(() => {
  expired = true;
  if (signsIn === undefined && !asking) void ask();
});
const stopAnswered = onAnswered(() => {
  expired = false;
});
onDestroy(() => {
  stopSignedOut();
  stopAnswered();
});

// Asked while signed in, because a proxy's 401 would look the same later.
void ask();
</script>

{#if expired && signsIn}
  <p role="alert" class="banner">
    Your sign-in has expired.
    <a href="/auth/login?return={encodeURIComponent(returnTo)}" target="_blank">Sign in</a>
  </p>
{/if}

<style lang="scss">
.banner {
  /* Above the overlays, one of which may hold the edit that could not save. */
  position: relative;
  z-index: 901;
  flex-shrink: 0;
  margin: 0;
  padding: var(--bc-space-3) var(--bc-space-7);
  border-left: 3px solid var(--bc-bad);
  background: var(--bc-bad-soft);
  color: var(--bc-bad);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
}

a {
  margin-left: var(--bc-space-3);
  color: inherit;
  font-weight: 600;
}
</style>
