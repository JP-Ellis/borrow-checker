<script lang="ts">
import type { ApiError, DeviceRequest } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import { asApiError } from '#lib/resource.svelte.ts';
import * as routes from './client.ts';

interface Props {
  /** The routes to ask. A QA page stands in for the server. */
  server?: Pick<typeof routes, 'me' | 'deviceRequest' | 'answerDevice'>;
}

const { server = routes }: Props = $props();
const id = $props.id();

/** The code as typed. */
let typed = $state('');
/** The computer that waits under `code`, once looked up. */
let found = $state.raw<DeviceRequest & { code: string }>();
/** What became of the computer, once answered. */
let outcome = $state<string>();
let failure = $state<string>();
/** The warning of an unanswered approval, shown beside a later failure. */
let kept = $state<string>();
let signedOut = $state(false);
let busy = $state(false);
/** The computer whose approval went unanswered, so it may be signed in. */
let unanswered: { code: string; warning: string } | undefined;
/** Whether the code field is back in place of a computer. */
let returned = false;

// The server reads a code in any case, with or without spaces and hyphens. A
// dot would change the path, so only letters and digits are sent.
const code = $derived(typed.replace(/[^a-z0-9]/gi, '').toUpperCase());

/** Runs one request about `about` at a time, and words its failure. */
async function send(about: string, request: () => Promise<void>): Promise<void> {
  if (busy) return;
  busy = true;
  failure = undefined;
  kept = undefined;
  signedOut = false;
  try {
    await request();
  } catch (cause) {
    const { error, message } = asApiError(cause);
    if (error.kind !== 'not_found' && unanswered?.code === about) kept = unanswered.warning;
    if (error.kind === 'signed_out') {
      signedOut = true;
    } else if (error.kind === 'not_found') {
      back();
      if (unanswered?.code === about) failure = unanswered.warning;
      else if (await signsIn()) failure = 'No computer is waiting with that code.';
      else failure = sentence(error.detail);
    } else if (error.kind === 'validation') {
      failure = sentence(error.detail);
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

/** Returns to the code field. */
function back(): void {
  returned ||= found !== undefined;
  found = undefined;
  failure = undefined;
  kept = undefined;
}

function lookUp(event: SubmitEvent): void {
  event.preventDefault();
  if (code === '') return;
  const asked = code;
  void send(asked, async () => {
    found = { ...(await server.deviceRequest(asked)), code: asked };
  });
}

/** Words an answer that may have taken effect, though it did not say so. */
function unsure(host: string, done: string, { status, message }: ApiError): string {
  const opening = status === undefined ? 'No answer came' : 'The server answered with an error';
  return `${opening}, so ${host} may have been ${done}. Check with borrow-checker token list. (${message})`;
}

function answer(approve: boolean): void {
  if (found === undefined) return;
  const { code: waiting, host } = found;
  void send(waiting, async () => {
    try {
      await server.answerDevice(waiting, approve);
    } catch (cause) {
      const error = asApiError(cause);
      if (!error.mayHaveRun) throw error;
      failure = unsure(host, approve ? 'approved' : 'denied', error);
      if (approve) unanswered = { code: waiting, warning: failure };
      return;
    }
    outcome = approve
      ? `${host} is signed in. You can close this page.`
      : `${host} was not signed in. You can close this page.`;
  });
}

/** Takes the focus from a control that has gone. */
function focus(element: HTMLElement): void {
  element.focus();
}
</script>

<main class="activate">
  <h1>Approve a computer</h1>

  {#if outcome !== undefined}
    <p role="status" class="outcome" tabindex="-1" {@attach focus}>{outcome}</p>
  {:else}
    {#if found === undefined}
      <form onsubmit={lookUp}>
        <label for="{id}-code">Code</label>
        <p class="hint">Enter the code that <code>borrow-checker login</code> shows.</p>
        <input
          id="{id}-code"
          {@attach (field) => {
            if (returned) field.focus();
          }}
          bind:value={typed}
          readonly={busy}
          autocomplete="off"
          autocapitalize="characters"
          spellcheck="false"
        >
        <button type="submit" class="primary" disabled={busy || code === ''}>Continue</button>
      </form>
    {:else}
      <!-- The focus goes to the details, so that no stray key press approves. -->
      <fieldset
        class="computer"
        aria-label="Computer that asks to sign in"
        aria-describedby="{id}-details"
        tabindex="-1"
        {@attach focus}
      >
        <dl id="{id}-details">
          <dt>Computer</dt>
          <dd>{found.host}</dd>
          <dt>Address</dt>
          <dd>{found.address}</dd>
        </dl>
      </fieldset>
      <p class="warning">Approve only a computer you are signing in now.</p>
      <div class="actions">
        <button type="button" class="primary" disabled={busy} onclick={() => answer(true)}>
          Approve
        </button>
        <button type="button" disabled={busy} onclick={() => answer(false)}>Deny</button>
      </div>
      <button type="button" class="quiet" disabled={busy} onclick={back}>Use another code</button>
    {/if}

    {#if kept !== undefined}
      <ErrorBanner message={kept} />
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
  /* A computer names itself, so its name may be one long word. */
  overflow-wrap: anywhere;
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

/* A fieldset is otherwise as wide as its longest word. */
.computer {
  min-width: 0;
  border: none;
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

.quiet {
  align-self: flex-start;
  padding-inline: 0;
  border-color: transparent;
  background: none;
  color: var(--bc-ink-mute);
  text-decoration: underline;
}

.signed_out a {
  margin-left: var(--bc-space-2);
  color: var(--bc-accent);
}
</style>
