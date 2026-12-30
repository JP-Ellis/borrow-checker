<script lang="ts">
import { onDestroy, tick } from 'svelte';
import type { TokenInfo, TokenKind } from '#lib/api/generated/contract.ts';
import * as routes from '#lib/auth/client.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import SkeletonBar from '#lib/components/SkeletonBar.svelte';
import { takeFocus } from '#lib/focus.ts';
import { asApiError, type Resource } from '#lib/resource.svelte.ts';
import { machineTokenWarning } from './access.ts';
import NewTokenForm from './NewTokenForm.svelte';
import TokenRow from './TokenRow.svelte';

interface Props {
  /** Who is signed in. */
  user: string | null;
  tokens: Pick<Resource<unknown, TokenInfo[]>, 'value' | 'error' | 'busy'>;
  /** The time to judge expiry by. */
  now: Date;
  /** The routes to write with. A QA page stands in for the server. */
  server: Pick<typeof routes, 'createToken' | 'revokeToken' | 'signOut' | 'signOutEverywhere'>;
  /** Reloads `tokens`. */
  changed: () => void;
  /** Runs once the server has signed this browser out. */
  signedOut: () => void;
  /** Reports what happened after the part of the page it belongs to had gone. */
  stranded: (message: string) => void;
}

/** The signed-in person's computers and machine tokens, and signing out. */
const { user, tokens, now, server, changed, signedOut, stranded }: Props = $props();
const id = $props.id();

const GROUPS: { kind: TokenKind; title: string; empty: string }[] = [
  {
    kind: 'login',
    title: 'Computers',
    empty: 'No computer has signed in with borrow-checker login.',
  },
  { kind: 'machine', title: 'Machine tokens', empty: 'No machine tokens.' },
];
const SKELETON_ROWS = [0, 1];

let adding = $state(false);
/** Whether signing out everywhere waits to be confirmed. */
let asking = $state(false);
let leaving = $state(false);
let failure = $state<string>();
const headings: Partial<Record<TokenKind, HTMLHeadingElement>> = {};
let newButton = $state<HTMLButtonElement>();
let everywhereButton = $state<HTMLButtonElement>();

let alive = true;
onDestroy(() => {
  alive = false;
});

/** Runs one sign-out. `lapsed` says what a 401 leaves behind. */
async function end(request: () => Promise<undefined>, lapsed: string): Promise<void> {
  if (leaving) return;
  leaving = true;
  failure = undefined;
  try {
    await request();
  } catch (cause) {
    const error = asApiError(cause);
    let message = `You were not signed out: ${error.message}`;
    if (error.error.kind === 'signed_out') {
      message = lapsed;
    } else if (error.mayHaveRun) {
      message = `${routes.noAnswer(error)}, so you may still be signed in. (${error.message})`;
    }
    if (!alive) stranded(message);
    failure = message;
    leaving = false;
    // Some of the tokens may have ended.
    if (error.mayHaveRun) changed();
    return;
  }
  signedOut();
}

async function closeForm(): Promise<void> {
  adding = false;
  await tick();
  newButton?.focus();
}

async function keep(): Promise<void> {
  asking = false;
  await tick();
  everywhereButton?.focus();
}
</script>

<!--
  The browser can keep the page for its Back button. It must not keep a secret
  there, and it comes back with the sign-out it was waiting on.
-->
<svelte:window
  onpagehide={() => {
    adding = false;
  }}
  onpageshow={(event) => {
    if (event.persisted) leaving = false;
  }}
/>

<div class="panel">
  <header>
    <h1>Access</h1>
    <span class="who">Signed in as {user}</span>
    <button
      type="button"
      disabled={leaving}
      onclick={() => end(server.signOut, 'This browser’s sign-in has already ended.')}
    >
      Sign out
    </button>
  </header>
  <p class="intro">Computers that ran <code>borrow-checker login</code>, and tokens for scripts.</p>

  {#if failure !== undefined}
    <ErrorBanner message={failure} />
  {/if}
  {#if tokens.error}
    <ErrorBanner message={`Error loading your computers and tokens: ${tokens.error.message}`} />
  {/if}

  {#each GROUPS as { kind, title, empty } (kind)}
    {const list = $derived(tokens.value?.filter((token) => token.kind === kind))}
    <section aria-labelledby="{id}-{kind}">
      <div class="group">
        <h2 id="{id}-{kind}" tabindex="-1" bind:this={headings[kind]}>{title}</h2>
        {#if kind === 'machine' && !adding}
          <button
            type="button"
            bind:this={newButton}
            onclick={() => {
              adding = true;
            }}
          >
            New token
          </button>
        {/if}
      </div>
      {#if kind === 'machine' && adding}
        <NewTokenForm {server} {now} {changed} {stranded} onclose={closeForm} />
      {/if}
      {#if list === undefined}
        {#if !tokens.error}
          <div class="loading" role="status" aria-label="{title.toLowerCase()} loading">
            {#each SKELETON_ROWS as row (row)}
              <SkeletonBar width="24rem" />
            {/each}
          </div>
        {/if}
      {:else if list.length === 0}
        <p class="empty">{empty}</p>
      {:else}
        <ul>
          {#each list as token (token.id)}
            <TokenRow
              {token}
              {now}
              {server}
              reloading={tokens.busy}
              {changed}
              {stranded}
              removed={() => {
                headings[kind]?.focus();
                changed();
              }}
            />
          {/each}
        </ul>
      {/if}
    </section>
  {/each}

  <div class="everywhere">
    {#if asking}
      <p>
        Every browser and computer signed in as you is signed out, this one included.
        {machineTokenWarning(tokens.value, now)}
      </p>
      <button
        type="button"
        class="danger"
        disabled={leaving}
        onclick={() =>
          end(
            server.signOutEverywhere,
            'Your sign-in has ended, so other computers and tokens may still work. Sign in again to check.',
          )}
      >
        confirm sign out everywhere
      </button>
      <button type="button" disabled={leaving} onclick={keep} {@attach takeFocus}>cancel</button>
    {:else}
      <button
        type="button"
        bind:this={everywhereButton}
        onclick={() => {
          asking = true;
        }}
      >
        Sign out everywhere
      </button>
    {/if}
  </div>
</div>

<style lang="scss">
@use 'mixins/focus';
@use '../settings';

.panel {
  @include settings.panel;

  display: flex;
  flex-direction: column;
  gap: var(--bc-space-5);
  /* The rows stack by the room the panel has. */
  container-type: inline-size;
  /* A person and a computer name themselves, perhaps in one long word. */
  overflow-wrap: anywhere;
}

header {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--bc-space-2) var(--bc-space-4);
}

h1 {
  @include settings.title;

  flex: 1;
  margin: 0;
}

.who,
.empty {
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-caption);
}

.intro {
  @include settings.intro;

  margin: 0;
}

.group {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: var(--bc-space-3);
  padding-bottom: var(--bc-space-2);
  border-bottom: 1px solid var(--bc-border);
}

h2 {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  font-weight: 600;
  color: var(--bc-ink-soft);
  text-transform: uppercase;
  letter-spacing: 0.06em;
  margin: 0;

  &:focus-visible { @include focus.focus-ring(2px); }
}

ul {
  list-style: none;
  margin: 0;
  padding: 0;
}

.empty {
  margin: var(--bc-space-3) 0 0;
}

.loading {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-3);
  margin-top: var(--bc-space-3);
  overflow: hidden;
}

.everywhere {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--bc-space-3);

  p {
    flex-basis: 100%;
    margin: 0;
    color: var(--bc-warn);
  }
}

button { @include settings.button; }

.danger { color: var(--bc-bad); }
</style>
