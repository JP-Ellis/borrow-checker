<script lang="ts">
import type { DeviceRequest } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import { asApiError } from '#lib/resource.svelte.ts';
import * as routes from './client.ts';

interface Props {
  /** The routes to ask. A QA page stands in for the server. */
  server?: Pick<typeof routes, 'me' | 'deviceRequest' | 'answerDevice'>;
}

const { server = routes }: Props = $props();

/** The code as typed. */
let typed = $state('');
/** The computer that waits under `code`, once looked up. */
let found = $state.raw<DeviceRequest & { code: string }>();
/** What became of the computer, once answered. */
let outcome = $state<string>();
let failure = $state<string>();
let signedOut = $state(false);
let busy = $state(false);

// The server reads a code in any case, with or without spaces and hyphens. A
// dot would change the path, so only letters and digits are sent.
const code = $derived(typed.replace(/[^a-z0-9]/gi, '').toUpperCase());

/** Runs one request at a time, and words its failure. */
async function send(request: () => Promise<void>, maybe?: string): Promise<void> {
  if (busy) return;
  busy = true;
  failure = undefined;
  signedOut = false;
  try {
    await request();
  } catch (cause) {
    const { error, message, mayHaveRun } = asApiError(cause);
    if (error.kind === 'signed_out') {
      signedOut = true;
    } else if (error.kind === 'not_found') {
      found = undefined;
      failure = (await signsIn())
        ? 'No computer is waiting with that code.'
        : sentence(error.detail);
    } else if (error.kind === 'validation') {
      failure = sentence(error.detail);
    } else if (mayHaveRun && maybe !== undefined) {
      failure = `No answer came, so ${maybe}: ${message}`;
    } else {
      failure = message;
    }
  } finally {
    busy = false;
  }
}

/** A server without sign-in answers every code as not found. */
async function signsIn(): Promise<boolean> {
  try {
    return (await server.me()).enabled;
  } catch {
    return true;
  }
}

function sentence(text: string): string {
  return `${text.charAt(0).toUpperCase()}${text.slice(1)}.`;
}

function lookUp(event: SubmitEvent): void {
  event.preventDefault();
  if (code === '') return;
  const asked = code;
  void send(async () => {
    found = { ...(await server.deviceRequest(asked)), code: asked };
  });
}

function answer(approve: boolean): void {
  if (found === undefined) return;
  const { code: waiting, host } = found;
  void send(
    async () => {
      await server.answerDevice(waiting, approve);
      outcome = approve
        ? `${host} is signed in. You can close this page.`
        : `${host} was not signed in. You can close this page.`;
    },
    `${host} may have been ${approve ? 'approved' : 'denied'}`,
  );
}
</script>

<main class="activate">
  <h1>Approve a computer</h1>

  {#if outcome !== undefined}
    <p role="status" class="outcome">{outcome}</p>
  {:else}
    {#if found === undefined}
      <form onsubmit={lookUp}>
        <label for="activate-code">Code</label>
        <p class="hint">Enter the code that <code>borrow-checker login</code> shows.</p>
        <input
          id="activate-code"
          bind:value={typed}
          readonly={busy}
          autocomplete="off"
          autocapitalize="characters"
          spellcheck="false"
        >
        <button type="submit" class="primary" disabled={busy || code === ''}>Continue</button>
      </form>
    {:else}
      <dl>
        <dt>Computer</dt>
        <dd>{found.host}</dd>
        <dt>Address</dt>
        <dd>{found.address}</dd>
      </dl>
      <p class="warning">Approve only a computer you are signing in now.</p>
      <div class="actions">
        <button type="button" class="primary" disabled={busy} onclick={() => answer(true)}>
          Approve
        </button>
        <button type="button" disabled={busy} onclick={() => answer(false)}>Deny</button>
      </div>
    {/if}

    {#if signedOut}
      <p role="alert" class="signed_out">
        You are signed out.
        <a href="/auth/login?return=%2Factivate" data-sveltekit-reload>Sign in</a>
      </p>
    {:else if failure !== undefined}
      <ErrorBanner message={failure} />
    {/if}
  {/if}
</main>

<style lang="scss">
@use 'mixins/interactive';

.activate {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-6);
  max-width: 420px;
  margin: 0 auto;
  padding: var(--bc-space-9) var(--bc-space-7);
}

h1 {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-heading);
}

form {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-3);
}

label,
dt {
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-label);
}

.hint {
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-caption);
}

input {
  padding: var(--bc-space-3) var(--bc-space-4);
  border: 1px solid var(--bc-border-strong);
  border-radius: var(--bc-radius-control);
  background: var(--bc-surface);
  color: var(--bc-ink);
  font-family: var(--bc-font-mono);
  text-transform: uppercase;
}

dd {
  margin-bottom: var(--bc-space-4);
  font-family: var(--bc-font-mono);
  /* A computer names itself, so its name may be one long word. */
  overflow-wrap: anywhere;
}

.warning { color: var(--bc-warn); }

.actions {
  display: flex;
  gap: var(--bc-space-3);
}

button {
  padding: var(--bc-space-3) var(--bc-space-7);
  border: 1px solid var(--bc-border-strong);
  border-radius: var(--bc-radius-control);
  background: var(--bc-surface);
  color: var(--bc-ink);
  cursor: pointer;

  @include interactive.button-interactive;

  &:disabled {
    cursor: default;
    opacity: 0.5;
  }
}

.primary {
  border-color: var(--bc-accent);
  background: var(--bc-accent-soft);
}

.signed_out a {
  margin-left: var(--bc-space-2);
  color: var(--bc-accent);
}
</style>
