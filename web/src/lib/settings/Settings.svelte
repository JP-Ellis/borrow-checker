<script lang="ts">
import type { AccountEntry } from '#lib/account-links.ts';
import { me } from '#lib/auth/client.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import { resource } from '#lib/resource.svelte.ts';
import { useSettings } from '#lib/stores/settings.svelte.ts';
import AccessSection from './access/AccessSection.svelte';
import AccountsSection from './accounts/AccountsSection.svelte';
import BackupSection from './BackupSection.svelte';
import CurrenciesSection from './CurrenciesSection.svelte';
import General from './General.svelte';
import { SECTIONS, sectionFromQuery } from './sections.ts';
import TransfersSection from './TransfersSection.svelte';

interface Props {
  /** The `?section=` value, which picks the section to open. */
  wanted: string | null;
  /** The path of the backup to highlight. */
  backup: string | null;
  /** What a link asked of the accounts table. */
  entry: AccountEntry | null;
  /** Runs once `entry` is applied, to drop it from the URL. */
  onentered: () => void;
}

/** The settings page: one section at a time, beside the list of them. */
const { wanted, backup, entry, onentered }: Props = $props();

const { info } = useSettings();

/** Whether the server signs people in, and who is signed in. */
const auth = resource(
  () => 'me' as const,
  () => me(),
);
/** Access shows once the server has said that it signs people in. */
const sections = $derived(SECTIONS.filter(({ id }) => id !== 'access' || auth.value?.enabled));

const linked = $derived(sectionFromQuery(wanted));
/** A press opens a section and leaves the URL. A link to another one wins. */
let chosen = $derived(linked);
const section = $derived(chosen === 'access' && auth.value?.enabled === false ? 'general' : chosen);
</script>

<!-- A sign-in in another tab can let a failed request through. -->
<svelte:window
  onfocus={() => {
    if (auth.value === undefined) auth.refetch();
  }}
/>

<div class="settings">
  <nav aria-label="settings sections">
    <div class="heading">Settings</div>
    {#each sections as { id, label } (id)}
      <button
        type="button"
        aria-current={section === id ? 'page' : undefined}
        data-testid={`settings-nav-${id}`}
        onclick={() => {
          chosen = id;
        }}
      >
        {label}
      </button>
    {/each}
  </nav>
  <div class="section">
    {#if section === 'general'}
      <General {info} />
    {:else if section === 'currencies'}
      <CurrenciesSection />
    {:else if section === 'accounts'}
      <AccountsSection {entry} {onentered} />
    {:else if section === 'backup'}
      <BackupSection wanted={backup} />
    {:else if section === 'transfers'}
      <TransfersSection />
    {:else if section === 'access'}
      {#if auth.value}
        <AccessSection user={auth.value.user} />
      {:else if auth.error}
        <ErrorBanner message={`Error loading the sign-in: ${auth.error.message}`} />
      {/if}
    {/if}
  </div>
</div>

<style lang="scss">
@use 'mixins/focus';
@use 'tokens/breakpoints' as bp;

.settings {
  display: flex;
  height: 100%;
  overflow: hidden;
}

nav {
  width: var(--bc-sidebar-width);
  flex-shrink: 0;
  border-right: 1px solid var(--bc-border);
  background: var(--bc-surface);
  overflow-y: auto;
  padding: var(--bc-space-3) 0;
}

.heading {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-dim);
  text-transform: uppercase;
  letter-spacing: 0.08em;
  padding: var(--bc-space-3) var(--bc-space-5) var(--bc-space-2);
}

button {
  display: block;
  width: 100%;
  text-align: start;
  padding: var(--bc-space-2) var(--bc-space-5) var(--bc-space-2) var(--bc-space-7);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink-soft);
  background: none;
  border: none;
  cursor: pointer;
  transition: background var(--bc-duration-fast) var(--bc-ease-out);

  &:hover { background: var(--bc-surface-alt); }
  &:focus-visible { @include focus.focus-ring(2px); }

  &[aria-current='page'] {
    background: var(--bc-accent-soft);
    color: var(--bc-accent);
  }
}

.section {
  flex: 1;
  min-width: 0;
  overflow-y: auto;
  position: relative;
  background: var(--bc-bg);
  container-type: inline-size;
}

/* A phone has no room beside the section, so the buttons go above it. */
@media (max-width: #{bp.$bp-md - 1px}) {
  .settings { flex-direction: column; }

  nav {
    display: flex;
    flex-wrap: wrap;
    width: auto;
    padding: 0;
    border-right: none;
    border-bottom: 1px solid var(--bc-border);
  }

  .heading { display: none; }

  button {
    width: auto;
    padding: var(--bc-space-3) var(--bc-space-4);
  }
}
</style>
