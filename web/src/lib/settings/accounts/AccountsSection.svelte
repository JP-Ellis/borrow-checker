<script lang="ts">
import { onDestroy, untrack } from 'svelte';
import { on } from 'svelte/events';
import type { AccountEntry } from '#lib/account-links.ts';
import { call, type TagInfo } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';
import { useCatalog } from '#lib/stores/catalog.svelte.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { useSettings } from '#lib/stores/settings.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import Accounts from './Accounts.svelte';
import { AccountDrafts } from './account-drafts.svelte.ts';

interface Props {
  /** What a link asked for. It waits for the accounts to load. */
  entry: AccountEntry | null;
  onentered: () => void;
}

/** Loads the accounts and writes their edits. */
const { entry, onentered }: Props = $props();

const catalog = useCatalog();
const currencies = useCurrencies();
const { info } = useSettings();
const toasts = useToasts();
const writes = useWriteEpoch();

const accounts = resource(
  () => ({ writes: writes.value }),
  async () => (await call('list_account_details')).value,
);
const tags = resource(
  () => 'list_tags' as const,
  async (command) => (await call(command)).value,
);
// Another window may have changed the ledger.
$effect(() =>
  on(window, 'focus', () => {
    accounts.refetch();
    tags.refetch();
  }),
);

const NO_TAGS: readonly TagInfo[] = [];
/** Turns a reload that brings nothing new into no change. */
const loadedTags = $derived(tags.value ?? NO_TAGS);
let known = $derived(loadedTags);

const money = $derived({ currencies: currencies.list, display: info.display_commodity });

let mounted = true;
onDestroy(() => {
  mounted = false;
});

const drafts = new AccountDrafts(
  () => accounts.value ?? [],
  () => money,
  {
    written: () => {
      // The epoch reloads the accounts here and wherever else they show.
      writes.bump();
      catalog.refresh();
    },
    failed: (message) => {
      if (!mounted) toasts.pushSticky('error', message);
    },
    warned: (warnings) => {
      const lines = warnings.map(({ message }) => message);
      toasts.pushSticky('warn', ['Account saved with warnings', ...lines].join('\n'));
    },
  },
);

let focus = $state<string | null>(null);
let applied: AccountEntry | null = null;
$effect(() => {
  // The accounts can load again before the URL drops the request.
  if (entry === null || entry === applied || accounts.value === undefined) return;
  applied = entry;
  const { draft, focus: wanted } = entry;
  untrack(() => {
    if (draft !== null) drafts.add(draft.type, draft.parent);
    focus = wanted;
    onentered();
  });
});
</script>

<Accounts
  {accounts}
  {drafts}
  tags={{
    list: known,
    add: (tag) => {
      known = [...known, tag];
      catalog.refresh();
    },
    error: tags.error,
    refetch: tags.refetch,
  }}
  {focus}
  outdated={accounts.valueKey?.writes !== writes.value && accounts.error === undefined}
/>
