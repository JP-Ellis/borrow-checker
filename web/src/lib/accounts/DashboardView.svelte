<script lang="ts">
import type { ComponentProps } from 'svelte';
import type { AccountNode, AccountStats, Amount } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import Sparkline from '#lib/components/Sparkline.svelte';
import StatCard from '#lib/components/StatCard.svelte';
import StatCards from '#lib/components/StatCards.svelte';
import { amountTone, displayMetaFor } from '#lib/display-meta.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { formatAmount, type Notation } from '#lib/wasm.ts';
import AccountHeader from './AccountHeader.svelte';
import ArchivedNote from './ArchivedNote.svelte';

interface Loading {
  /** Why the current request failed. */
  error: string | undefined;
  /** Whether a request for something newer is running. */
  busy: boolean;
}

interface Props {
  node: AccountNode;
  include: { on: boolean };
  /** The dates the figures cover, such as `June 2026`. */
  range: string;
  /** `value` is `undefined` while there is nothing to show for `node`. */
  stats: Loading & { value: AccountStats | undefined };
  chart: Loading & ComponentProps<typeof Sparkline>;
  detail: ComponentProps<typeof AccountHeader>['detail'];
}

const { node, include, range, stats, chart, detail }: Props = $props();

const currencies = useCurrencies();
const internal = $derived(
  stats.value && amountTone(stats.value.internal.value) !== 'neutral'
    ? stats.value.internal
    : undefined,
);

function text(amount: Amount | undefined, notation: Notation = 'standard'): string {
  if (amount === undefined) return '—';
  return formatAmount(amount, displayMetaFor(amount.currency_code, currencies.list), notation);
}
</script>

<section aria-label="account dashboard" aria-busy={stats.busy || chart.busy}>
  {#if node.has_sub_accounts}
    <label>
      <input type="checkbox" bind:checked={include.on}>
      include sub-accounts
    </label>
  {/if}

  {#key node.id}
    <AccountHeader {node} {detail} />
  {/key}

  {#if stats.error !== undefined}
    <div class="error"><ErrorBanner message={stats.error} /></div>
  {/if}

  <div class={{ busy: stats.busy }}>
    <div class="balance_row">
      <span class="balance" data-testid="dashboard-balance"
        >{text(stats.value?.closing_balance)}</span
      >
      <span class="balance_meta">// closing</span>
      {#if stats.value?.real_closing}
        <span class="balance_real" data-testid="dashboard-real-balance"
          >real {text(stats.value.real_closing)}</span
        >
      {/if}
    </div>
    <div class="balance_sub">
      <span class="opening">opening {text(stats.value?.opening_balance)}</span>
      <span
        class={stats.value && amountTone(stats.value.net.value) === 'negative'
          ? 'net_bad'
          : 'net_good'}
        >net {text(stats.value?.net)}</span
      >
      {#if stats.value?.includes_archived}
        <ArchivedNote />
      {/if}
    </div>

    <div class="cards">
      <StatCards count={internal ? 4 : 3}>
        <StatCard label="inflow" value={text(stats.value?.inflow, 'magnitude')} sub={range} />
        <StatCard label="outflow" value={text(stats.value?.outflow, 'magnitude')} sub={range} />
        {#if internal}
          <StatCard label="internal" value={text(internal, 'magnitude')} sub={range} />
        {/if}
        <StatCard
          label="transactions"
          value={stats.value === undefined ? '—' : String(stats.value.tx_count)}
          sub={range}
          testid="dashboard-tx-count"
        />
      </StatCards>
    </div>
  </div>

  <div class={{ busy: chart.busy }} data-testid="dashboard-sparkline">
    {#if chart.error !== undefined}
      <ErrorBanner message={chart.error} />
    {:else}
      <Sparkline title={chart.title} points={chart.points} />
    {/if}
  </div>
</section>

<style lang="scss">
section {
  position: relative;
  padding: var(--bc-space-7) var(--bc-space-7) var(--bc-space-6);
  background: var(--bc-surface);
  border-bottom: 1px solid var(--bc-border);
}

/* The delay keeps a quick reply from flickering. */
.busy {
  opacity: 0.4;
  transition: opacity var(--bc-duration-fast) var(--bc-ease-out) 150ms;
}

label {
  display: flex;
  width: fit-content;
  align-items: center;
  gap: var(--bc-space-1);
  margin-bottom: var(--bc-space-2);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-soft);
  cursor: pointer;
}

.error,
.cards { margin-bottom: var(--bc-space-6); }

.balance_row {
  display: flex;
  align-items: baseline;
  gap: var(--bc-space-4);
  margin-bottom: var(--bc-space-6);
}

.balance {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-display);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.015em;
  color: var(--bc-ink);
}

.balance_meta {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-comment);
}

.balance_real {
  margin-left: var(--bc-space-2);
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-caption);
  font-variant-numeric: tabular-nums;
}

.balance_sub {
  display: flex;
  flex-wrap: wrap;
  gap: var(--bc-space-1) var(--bc-space-4);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  margin-top: var(--bc-space-1);
}

.opening { color: var(--bc-ink-mute); }
.net_good { color: var(--bc-good); }
.net_bad { color: var(--bc-bad); }
</style>
