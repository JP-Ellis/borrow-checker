<script lang="ts">
import { onDestroy, untrack } from 'svelte';
import type { CreatedToken } from '#lib/api/generated/contract.ts';
import * as routes from '#lib/auth/client.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import { takeFocus } from '#lib/focus.ts';
import { isIsoDate, isoDate } from '#lib/period.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import { defaultExpiry, endOfDay } from './access.ts';

interface Props {
  server: Pick<typeof routes, 'createToken'>;
  now: Date;
  /** Reloads the list. */
  changed: () => void;
  stranded: (message: string) => void;
  onclose: () => void;
}

/**
 * Makes a machine token and shows its secret. The secret is held here alone, so
 * closing the panel drops it.
 */
const { server, now, changed, stranded, onclose }: Props = $props();
const id = $props.id();

let name = $state('');
let expires = $state(untrack(() => defaultExpiry(now)));
let nameError = $state<string>();
let expiryError = $state<string>();
let failure = $state<string>();
/** The warning of an unanswered create, whose token may exist. */
let unanswered = $state<string>();
let busy = $state(false);
let made = $state.raw<CreatedToken>();
let copied = $state<boolean>();

let alive = true;
onDestroy(() => {
  alive = false;
});

async function create(event: SubmitEvent): Promise<void> {
  event.preventDefault();
  if (busy || name.trim() === '') return;
  nameError = undefined;
  failure = undefined;
  // `now` can be a day old on a page left open.
  const later = isIsoDate(expires) && expires > isoDate(new Date());
  expiryError = later ? undefined : 'Pick a date after today.';
  if (!later) return;
  busy = true;
  const asked = name;
  try {
    const reply = await server.createToken({ name: asked, expires_at: endOfDay(expires) });
    changed();
    if (alive) made = reply;
    else
      stranded(`The token ${reply.info.name} was made, but its secret was not shown. Revoke it.`);
  } catch (cause) {
    const error = asApiError(cause);
    if (error.error.kind === 'conflict') {
      nameError = routes.sentence(error.error.detail);
    } else if (error.mayHaveRun) {
      unanswered = `${routes.noAnswer(error)}, so the token may have been made. Its secret cannot be shown again: if ${asked} is listed, revoke it. (${error.message})`;
      changed();
    } else {
      failure = error.message;
    }
    if (!alive) stranded(unanswered ?? `The token ${asked} was not made: ${error.message}`);
  } finally {
    busy = false;
  }
}

async function copy(secret: string): Promise<void> {
  copied = undefined;
  try {
    // Absent outside a secure context, which throws here too.
    await navigator.clipboard.writeText(secret);
    copied = true;
  } catch {
    copied = false;
  }
}
</script>

{#if made === undefined}
  <form class="card" aria-label="New token" novalidate onsubmit={create}>
    <label for="{id}-name">Name</label>
    <input
      id="{id}-name"
      {@attach takeFocus}
      bind:value={name}
      readonly={busy}
      autocomplete="off"
      spellcheck="false"
      aria-invalid={nameError !== undefined}
      aria-describedby={nameError === undefined ? undefined : `${id}-name-error`}
      oninput={() => {
        nameError = undefined;
      }}
    >
    {#if nameError !== undefined}
      <p class="invalid" id="{id}-name-error" role="alert">{nameError}</p>
    {/if}
    <label for="{id}-expires">Expires</label>
    <input
      id="{id}-expires"
      type="date"
      bind:value={expires}
      readonly={busy}
      aria-invalid={expiryError !== undefined}
      aria-describedby={expiryError === undefined ? undefined : `${id}-expires-error`}
    >
    {#if expiryError !== undefined}
      <p class="invalid" id="{id}-expires-error" role="alert">{expiryError}</p>
    {/if}
    {#if unanswered !== undefined}
      <ErrorBanner message={unanswered} />
    {/if}
    {#if failure !== undefined}
      <ErrorBanner message={failure} />
    {/if}
    <div class="actions">
      <button type="submit" disabled={busy || name.trim() === ''}>Create</button>
      <button type="button" disabled={busy} onclick={onclose}>Cancel</button>
    </div>
  </form>
{:else}
  <fieldset class="card" aria-label="New token">
    <p>Token for {made.info.name}. Copy it now: it cannot be shown again.</p>
    <code class="secret">{made.token}</code>
    {#if copied === true}
      <p role="status">Copied.</p>
    {:else if copied === false}
      <p class="invalid" role="alert">Could not copy. Select the token and copy it by hand.</p>
    {/if}
    <div class="actions">
      <button type="button" {@attach takeFocus} onclick={() => made && copy(made.token)}>
        Copy
      </button>
      <button type="button" onclick={onclose}>Done</button>
    </div>
  </fieldset>
{/if}

<style lang="scss">
@use 'mixins/focus';
@use '../settings';

.card {
  /* A fieldset is otherwise as wide as its longest word. */
  min-width: 0;
  margin-inline: 0;
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-3);
  margin-top: var(--bc-space-3);
  padding: var(--bc-space-5);
  border: 1px solid var(--bc-border-strong);
  border-radius: var(--bc-radius-card);
  background: var(--bc-surface);
}

p {
  margin: 0;
}

label {
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-caption);
}

input {
  max-width: 24rem;
  min-width: 0;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
  color: var(--bc-ink);
  background: var(--bc-surface-alt);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  padding: var(--bc-space-2) var(--bc-space-3);

  &:focus-visible { @include focus.focus-ring(2px); }
  &[aria-invalid='true'] { border-color: var(--bc-bad); }
}

.invalid {
  color: var(--bc-bad);
  font-size: var(--bc-text-caption);
}

.secret {
  padding: var(--bc-space-3);
  background: var(--bc-surface-alt);
  border-radius: var(--bc-radius-control);
  font-family: var(--bc-font-mono);
  overflow-wrap: anywhere;
  user-select: all;
}

.actions {
  display: flex;
  gap: var(--bc-space-3);
}

button { @include settings.button; }
</style>
