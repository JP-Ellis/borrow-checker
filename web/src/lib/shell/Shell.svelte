<script module lang="ts">
import { local, session } from '#lib/storage.ts';
import {
  EMPTY_URL_STATE,
  LAST_LOCATION_KEY,
  mirrorEntry,
  parseSearch,
  restoreMessage,
  searchOf,
  shouldReplay,
  TAB_SEEN_KEY,
} from '#lib/url-state.ts';

/** Set by the first mount, so a return from a QA page never replays. */
let replayConsidered = false;

/** The saved location to show in place of `url`, asked once per page load. */
function takeReplay(url: { pathname: string; search: string }): string | null {
  if (replayConsidered) return null;
  replayConsidered = true;
  const tabSeen = session.get(TAB_SEEN_KEY) !== null;
  session.set(TAB_SEEN_KEY, '1');
  return shouldReplay(url.pathname, url.search, local.get(LAST_LOCATION_KEY), tabSeen);
}
</script>

<script lang="ts">
import { onMount, type Snippet, untrack } from 'svelte';
import type { SettingsInfo } from '#lib/api/generated/contract.ts';
import SignedOutBanner from '#lib/auth/SignedOutBanner.svelte';
import ToastHost from '#lib/components/ToastHost.svelte';
import { catalogStore, provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { currencyStore, provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { metaKeyStore, provideMetaKeys } from '#lib/stores/meta-keys.svelte.ts';
import { NewTransactionStore, provideNewTransaction } from '#lib/stores/new-transaction.svelte.ts';
import { PaletteStore, providePalette } from '#lib/stores/palette.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { provideSignIn, signInStore } from '#lib/stores/sign-in.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { provideTransactionLink, TransactionLink } from '#lib/stores/transaction-link.ts';
import NewTransactionOverlay from '#lib/transactions/NewTransactionOverlay.svelte';
import { provideWriteEpoch, WriteEpoch } from '#lib/write-epoch.svelte.ts';
import { goto } from '$app/navigation';
import { page } from '$app/state';
import CommandPalette from './CommandPalette.svelte';
import TopBar from './TopBar.svelte';

interface Props {
  /** The settings for as long as the shell is mounted. */
  settings: SettingsInfo;
  /** Why `settings` are the fallback, shown as a toast. */
  loadError?: string | undefined;
  children: Snippet;
}

const { settings, loadError, children }: Props = $props();

const { periodDefaults } = provideSettings(untrack(() => settingsStore(settings)));
provideCurrencies(currencyStore());
provideMetaKeys(metaKeyStore());
provideCatalog(catalogStore());
provideWriteEpoch(new WriteEpoch());
provideSignIn(signInStore(() => page.url.pathname + page.url.search));
providePalette(new PaletteStore());
const newTransaction = provideNewTransaction(new NewTransactionStore());
const toasts = provideToasts(new ToastStore());
const filter = provideFilter(
  new FilterStore(
    () => page.url,
    // The palette stays focused through a commit, and a page keeps its scroll.
    (url, history) => void goto(url, { replace: history === 'replace', reset: false }),
    periodDefaults,
  ),
);
provideTransactionLink(new TransactionLink(filter));

// MARK: Sign-in banner

let bannerHeight = $state(0);
/** Where the banner under the top bar ends. The overlays start below it. */
const bannerEnd = $derived(
  bannerHeight === 0 ? undefined : `calc(var(--bc-topbar-height) + ${bannerHeight}px)`,
);

// MARK: URL

// Read before the mirror below overwrites the saved location.
const replay = takeReplay(page.url);

$effect(() => {
  const { pathname, search } = page.url;
  const { state, canonical } = parseSearch(search, periodDefaults);
  if (!canonical) untrack(() => filter.open(pathname, state, 'replace'));
});

$effect(() => {
  const entry = mirrorEntry(page.url.pathname, page.url.search);
  if (entry !== null) local.set(LAST_LOCATION_KEY, entry);
});

async function restore(location: string): Promise<void> {
  try {
    await goto(location, { replace: true });
  } catch {
    // The saved page may not exist in this version. The dashboard stays.
    return;
  }
  const message = restoreMessage(parseSearch(searchOf(location), periodDefaults).state);
  if (message === null) return;
  toasts.push('info', message, {
    label: 'Clear',
    onActivate: () => filter.set(EMPTY_URL_STATE, 'push'),
  });
}

// After mount, so the toast host's live region announces both.
onMount(() => {
  if (loadError !== undefined) toasts.push('error', loadError);
  if (replay !== null) void restore(replay);
});
</script>

<!-- A link keeps the focus and scroll position where they are. -->
<div class="console-shell" data-sveltekit-reset="false" style:--bc-banner-end={bannerEnd}>
  <TopBar pathname={page.url.pathname} />
  <SignedOutBanner bind:height={bannerHeight} />
  <main class="console-main">{@render children()}</main>
  {#if newTransaction.seed !== null}
    <NewTransactionOverlay
      account={newTransaction.seed.account}
      onclose={() => newTransaction.close()}
    />
  {/if}
  <CommandPalette />
  <ToastHost />
</div>
