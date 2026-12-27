<script lang="ts">
import { onDestroy, untrack } from 'svelte';
import { on } from 'svelte/events';
import { type AccountNode, call } from '#lib/api/generated/contract.ts';
import { accountPaths } from '#lib/components/account-path.ts';
import { loadErrorText } from '#lib/load-error.ts';
import { asApiError, resource } from '#lib/resource.svelte.ts';
import { useFilter } from '#lib/stores/filter.svelte.ts';
import { usePalette } from '#lib/stores/palette.svelte.ts';
import { type ToastAction, useToasts } from '#lib/stores/toasts.svelte.ts';
import { latestWindow } from '#lib/url-state.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import AccountBar from './AccountBar.svelte';
import Dashboard from './Dashboard.svelte';
import Register from './Register.svelte';
import { registerPages } from './register-pages.svelte.ts';
import { registerFilter, type StatsKey, statsArgs } from './register-query.ts';
import { descendantsOf } from './tree.ts';

interface Props {
  node: AccountNode;
  /** Every account. */
  nodes: readonly AccountNode[];
  /** The "include sub-accounts" toggle. */
  include: { on: boolean };
  /** The element that scrolls the view. */
  scroller: HTMLElement;
}

/**
 * The bar, dashboard and register of one account. Mount one per account, so nothing of
 * the last account shows under the next.
 */
const { node, nodes, include, scroller }: Props = $props();

const filter = useFilter();
const palette = usePalette();
const toasts = useToasts();
const writes = useWriteEpoch();
const query = $derived(filter.filter.query ?? '');

const path = $derived(accountPaths(nodes).find(({ id }) => id === node.id)?.name ?? node.name);

const stats = resource(
  (): StatsKey => ({
    args: statsArgs(query, filter.window, node, include.on),
    writes: writes.value,
  }),
  async ({ args }) => (await call('get_account_stats', args)).value,
);

let registerView: Register;
const register = registerPages(
  () => ({
    filter: registerFilter(query, filter.window),
    account_id: node.id,
    include_descendants: include.on,
  }),
  () => writes.value,
);

/** Follows the rows on screen, so a category never belongs to other figures. */
const focalAccounts = $derived(
  new Set([node.id, ...(register.scope?.include_descendants ? descendantsOf(nodes, node.id) : [])]),
);

const failure = $derived(
  register.error && loadErrorText("Couldn't load transactions", register.error, query),
);
/** Opens the query as it stands when pressed, with any term added since. */
const editQuery: ToastAction = {
  label: 'edit query',
  onActivate: () => palette.editQuery(filter.filter.query ?? ''),
};
$effect(() => {
  if (failure === undefined) return;
  const refused = untrack(() => register.error?.error.kind === 'query');
  toasts.push('error', failure, refused ? editQuery : undefined);
});

// Another window may have changed the ledger.
$effect(() =>
  on(window, 'focus', () => {
    stats.refetch();
    register.refetch();
  }),
);

// Asks two screens before the end, so the rows arrive before the user does.
$effect(() =>
  on(scroller, 'scroll', () => {
    const { scrollHeight, scrollTop, clientHeight } = scroller;
    if (scrollHeight - scrollTop - clientHeight < clientHeight * 2) register.extend('scroll');
  }),
);

// MARK: Jump to latest

let jumping = $state(false);
let mounted = true;
onDestroy(() => (mounted = false));

/** Shows the period of the newest row that all time would list. */
async function jumpToLatest() {
  const { window } = filter;
  if (window.kind === 'all_time') return;
  const asked = query;
  jumping = true;
  try {
    const request = {
      filter: registerFilter(asked, { kind: 'all_time' }),
      account_id: node.id,
      include_descendants: include.on,
      cursor: null,
      limit: 1,
    };
    const { rows } = (await call('register_page', { request })).value;
    // The answer is for a view the user has left.
    if (!mounted || query !== asked || filter.window !== window) return;
    if (rows[0] === undefined) {
      toasts.push('info', 'No matching transactions');
    } else {
      filter.setWindow(latestWindow(window.period, rows[0].transaction.date), 'replace');
    }
  } catch (cause) {
    toasts.push('error', loadErrorText("Couldn't load transactions", asApiError(cause), asked));
  } finally {
    jumping = false;
  }
}
</script>

<AccountBar {path} {stats} onadd={() => registerView.openDraft()} />
<Dashboard {node} {nodes} {include} {stats} />
<Register
  bind:this={registerView}
  {node}
  {register}
  {failure}
  {nodes}
  {focalAccounts}
  latest={{ run: () => void jumpToLatest(), busy: jumping }}
  {scroller}
/>
