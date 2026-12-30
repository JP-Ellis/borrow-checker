<script lang="ts">
import { onDestroy, tick } from 'svelte';
import type { TokenInfo } from '#lib/api/generated/contract.ts';
import * as routes from '#lib/auth/client.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import { asApiError } from '#lib/resource.svelte.ts';
import { expiryText, isExpired, lastUsedText } from './access.ts';

interface Props {
  token: TokenInfo;
  now: Date;
  server: Pick<typeof routes, 'revokeToken'>;
  /** Reloads the list. */
  changed: () => void;
  /** Runs once the server no longer has the token. */
  removed: () => void;
  stranded: (message: string) => void;
}

/** One computer or machine token, and revoking it. */
const { token, now, server, changed, removed, stranded }: Props = $props();

const expired = $derived(isExpired(token, now));
const verb = $derived(expired ? 'Remove' : 'Revoke');
const question = $derived.by(() => {
  if (expired) return `Remove ${token.name} from the list?`;
  return token.kind === 'login'
    ? `Revoke ${token.name}? That computer is signed out.`
    : `Revoke ${token.name}? Whatever uses it stops working.`;
});

/** `asking` waits for a confirmation, and `revoking` for the server. */
let step = $state<'idle' | 'asking' | 'revoking'>('idle');
let failure = $state<string>();
let button = $state<HTMLButtonElement>();

let alive = true;
onDestroy(() => {
  alive = false;
});

async function revoke(): Promise<void> {
  step = 'revoking';
  failure = undefined;
  try {
    await server.revokeToken(token.id);
  } catch (cause) {
    const error = asApiError(cause);
    // A token the server does not know is already gone.
    if (error.status !== 404) {
      const message = error.mayHaveRun
        ? `${routes.noAnswer(error)}, so ${token.name} may have been revoked. (${error.message})`
        : `${token.name} was not revoked: ${error.message}`;
      if (!alive) stranded(message);
      failure = message;
      step = 'idle';
      if (error.mayHaveRun) changed();
      return;
    }
  }
  // The row stays busy until the reload drops it.
  if (alive) removed();
}

async function keep(): Promise<void> {
  step = 'idle';
  await tick();
  button?.focus();
}

/** Takes the focus when a control appears in place of the one pressed. */
function focus(element: HTMLElement): void {
  element.focus();
}
</script>

<li>
  <span class="name">{token.name}</span>
  <span class="used">{lastUsedText(token, now)}</span>
  <span class={{ expired }}>{expiryText(token, now)}</span>
  {#if step === 'idle'}
    <button
      type="button"
      bind:this={button}
      aria-label="{verb} {token.name}"
      onclick={() => {
        step = 'asking';
      }}
    >
      {verb}
    </button>
  {:else}
    <div class="confirm">
      <span role="status">{question}</span>
      <button type="button" class="danger" disabled={step === 'revoking'} onclick={revoke}>
        confirm {verb.toLowerCase()}
      </button>
      <button type="button" disabled={step === 'revoking'} onclick={keep} {@attach focus}>
        cancel
      </button>
    </div>
  {/if}
  {#if failure !== undefined}
    <div class="failure"><ErrorBanner message={failure} /></div>
  {/if}
</li>

<style lang="scss">
@use '../settings';
@use 'tokens/breakpoints' as bp;

li {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 11rem 13rem 5rem;
  align-items: center;
  gap: var(--bc-space-2) var(--bc-space-4);
  padding: var(--bc-space-3) 0;
  border-bottom: 1px solid var(--bc-border);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
}

.used { color: var(--bc-ink-mute); }

.expired { color: var(--bc-warn); }

button {
  @include settings.button;

  justify-self: end;
}

.danger { color: var(--bc-bad); }

.confirm,
.failure {
  grid-column: 1 / -1;
}

.confirm {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  align-items: center;
  gap: var(--bc-space-3);

  span {
    margin-right: auto;
    color: var(--bc-warn);
  }
}

@container (max-width: #{bp.$bp-md - 1px}) {
  li {
    grid-template-columns: minmax(0, 1fr);
  }

  button { justify-self: start; }

  .confirm { justify-content: flex-start; }
}
</style>
