<script lang="ts">
import { onDestroy } from 'svelte';
import type { AccountNode, AccountRef } from '#lib/api/generated/contract.ts';
import type { Resource } from '#lib/resource.svelte.ts';
import { useSignIn } from '#lib/stores/sign-in.svelte.ts';
import type { Saved } from './editor.svelte.ts';
import NewTransaction from './NewTransaction.svelte';

interface Props {
  /** The account of the first leg, if any. */
  account: AccountRef | null;
  /** Every account. A list that loaded stays through a later failure, so the draft does too. */
  accounts: Pick<Resource<unknown, readonly AccountNode[]>, 'value' | 'error'>;
  onsaved: (saved: Saved) => void;
  onclose: () => void;
}

/**
 * A new transaction over the page. It keeps the focus inside while it is open,
 * and hands it back when it closes.
 */
const { account, accounts, onsaved, onclose }: Props = $props();

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), ' +
  'textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

const signIn = useSignIn();

let dialog: HTMLElement;
let saving = $state(false);

// Read before the form inside takes the focus.
const opener = document.activeElement;
onDestroy(() => {
  if (opener instanceof HTMLElement) opener.focus();
});

const ready = $derived(accounts.value !== undefined);
$effect(() => {
  // The form focuses a box of its own.
  if (!ready) dialog.focus();
});

/** A save that fails needs the draft, so nothing closes it before the answer. */
function close() {
  if (!saving) onclose();
}

function onkeydown(event: KeyboardEvent) {
  if (event.defaultPrevented) return;
  if (event.key === 'Escape') {
    event.preventDefault();
    close();
  } else if (event.key === 'Tab') {
    wrapTab(event);
  }
}

/** Moves Tab from the last control to the first, and Shift+Tab back. */
function wrapTab(event: KeyboardEvent) {
  const controls = [...dialog.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
    // A hidden element has no offset parent.
    (element) => element.offsetParent !== null && element.closest('[inert]') === null,
  );
  const active = document.activeElement;
  const within = active !== dialog && dialog.contains(active);
  const [edge, target] = event.shiftKey
    ? [controls[0], controls.at(-1)]
    : [controls.at(-1), controls[0]];
  if (within && active !== edge) return;
  event.preventDefault();
  target?.focus();
}

// A drag between the backdrop and the dialog also ends in a click on the
// backdrop, their common ancestor.
let pressed = false;
let released = false;
const isBackdrop = ({ target, currentTarget }: Event) => target === currentTarget;
</script>

<!-- biome-ignore lint/a11y/noStaticElementInteractions: Escape inside the dialog closes it too -->
<div
  class="overlay"
  role="presentation"
  data-testid="new-transaction-overlay"
  onmousedown={(event) => {
    pressed = isBackdrop(event);
  }}
  onmouseup={(event) => {
    released = isBackdrop(event);
  }}
  onclick={(event) => {
    if (pressed && released && isBackdrop(event)) close();
  }}
>
  <div
    bind:this={dialog}
    class="dialog"
    role="dialog"
    aria-modal="true"
    aria-label="New transaction"
    tabindex="-1"
    {onkeydown}
  >
    <div class="header">
      <h2>New transaction</h2>
      <button
        type="button"
        aria-label="close"
        data-testid="new-transaction-close"
        disabled={saving}
        onclick={close}
      >
        ✕
      </button>
    </div>
    {#if accounts.value !== undefined}
      <NewTransaction {account} nodes={accounts.value} {onsaved} {onclose} bind:saving />
    {:else if accounts.error}
      <p class="error" role="alert">Couldn't load accounts: {accounts.error.message}</p>
    {:else}
      <p role="status">loading accounts…</p>
    {/if}
    <!-- Tab stays in the dialog, so the banner's link is out of its reach. -->
    {#if signIn.lapsed}
      <p class="lapsed">
        Your sign-in has expired.
        <a href={signIn.href} target="_blank">Sign in</a>
      </p>
    {/if}
  </div>
</div>

<style lang="scss">
@use 'mixins/focus';
@use 'tokens/breakpoints' as bp;

.overlay {
  position: fixed;
  inset: 0;
  z-index: 900;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding: var(--bc-space-9) var(--bc-space-4);
  /* Below the sign-in banner while it shows. */
  padding-top: calc(var(--bc-banner-end, 0px) + var(--bc-space-9));
  scroll-padding-top: var(--bc-banner-end, 0px);
  overflow-y: auto;
  background: oklch(0 0 0 / 0.5);

  @media (max-width: #{bp.$bp-md - 1px}) {
    padding: var(--bc-space-4) var(--bc-space-2);
    padding-top: calc(var(--bc-banner-end, 0px) + var(--bc-space-4));
  }
}

.dialog {
  width: 100%;
  max-width: 960px;
  background: var(--bc-surface);
  border: 1px solid var(--bc-border-strong);
  border-radius: var(--bc-radius-card);
  box-shadow: 0 8px 32px oklch(0 0 0 / 0.4);

  &:focus { outline: none; }
}

.header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--bc-space-3);
  padding: var(--bc-space-3) var(--bc-space-5);
  border-bottom: 1px solid var(--bc-border);
}

h2 {
  margin: 0;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-label);
  font-weight: 600;
  color: var(--bc-ink);
}

button {
  padding: var(--bc-space-1) var(--bc-space-2);
  background: none;
  border: 1px solid transparent;
  border-radius: var(--bc-radius-control);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-label);
  color: var(--bc-ink-soft);
  cursor: pointer;

  &:hover:enabled {
    background: var(--bc-surface-alt);
    color: var(--bc-ink);
  }

  &:focus-visible { @include focus.focus-ring(2px); }

  &:disabled {
    opacity: 0.6;
    cursor: default;
  }
}

p {
  margin: 0;
  padding: var(--bc-space-5);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-mute);
}

.error,
.lapsed { color: var(--bc-bad); }

a {
  margin-left: var(--bc-space-2);
  color: inherit;
  font-weight: 600;

  &:focus-visible { @include focus.focus-ring(2px); }
}
</style>
