<script lang="ts">
import type { AccountStats, Amount } from '#lib/api/generated/contract.ts';
import { displayMetaFor } from '#lib/display-meta.ts';
import type { Resource } from '#lib/resource.svelte.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { formatAmount } from '#lib/wasm.ts';

interface Props {
  /** The full path, such as `Assets :: Bank :: Savings`. */
  path: string;
  stats: Pick<Resource<unknown, AccountStats>, 'value' | 'error' | 'busy'>;
  /** Starts a new transaction in the account. */
  onadd: () => void;
}

/**
 * The account's path and closing balance, pinned above the page. Under a
 * filter, the real balance stands beside the filtered one.
 */
const { path, stats, onadd }: Props = $props();

const currencies = useCurrencies();
const shown = $derived(stats.error === undefined ? stats.value : undefined);

function text(amount: Amount): string {
  return formatAmount(amount, displayMetaFor(amount.currency_code, currencies.list), 'standard');
}
</script>

<div class="bar" data-testid="account-bar">
  <!-- RTL clips the path from the left, so the account's own name stays in
       view. The inner span keeps the text left to right. -->
  <span class="path" title={path} data-testid="account-path"
    ><span class="path_text">{path}</span></span
  >
  <span class="sep">/</span>
  <span class={['figures', stats.busy && 'busy']} aria-busy={stats.busy}>
    <span class="balance" data-testid="sticky-balance"
      >{shown ? text(shown.closing_balance) : '—'}</span
    >
    {#if shown?.real_closing}
      <span class="balance_real" data-testid="sticky-real-balance"
        >real {text(shown.real_closing)}</span
      >
    {/if}
  </span>
  <button type="button" aria-label="+ tx: add transaction" data-testid="add-tx" onclick={onadd}>
    + tx <kbd>↵</kbd>
  </button>
</div>

<style lang="scss">
@use 'mixins/focus';

.bar {
  position: sticky;
  top: 0;
  z-index: var(--bc-z-raised);
  display: flex;
  align-items: center;
  gap: var(--bc-space-4);
  height: var(--bc-account-bar-height);
  padding: 0 var(--bc-space-7);
  background: var(--bc-surface);
  border-bottom: 2px solid var(--bc-border-strong);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  white-space: nowrap;
}

.path {
  flex: 0 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  direction: rtl;
  text-align: left;
  font-weight: 600;
  color: var(--bc-ink);
  font-size: var(--bc-text-label);
}

.path_text {
  direction: ltr;
  unicode-bidi: isolate;
}

.sep,
.figures,
button { flex-shrink: 0; }

.busy {
  opacity: 0.4;
  transition: opacity var(--bc-duration-fast) var(--bc-ease-out) 150ms;
}

@container accounts-main (max-width: 419px) {
  .bar { padding: 0 var(--bc-space-3); gap: var(--bc-space-2); }
  .balance_real,
  kbd { display: none; }
}

.sep { color: var(--bc-ink-dim); }
.balance { color: var(--bc-good); font-weight: 600; }

.balance_real {
  margin-left: var(--bc-space-2);
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-caption);
  font-variant-numeric: tabular-nums;
}

button {
  margin-left: auto;
  padding: var(--bc-space-1) var(--bc-space-3);
  border: 1px solid var(--bc-accent);
  border-radius: var(--bc-radius-control);
  background: var(--bc-accent);
  color: white;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  cursor: pointer;

  &:focus-visible { @include focus.focus-ring(2px); }
}

kbd {
  padding: 0 var(--bc-space-1);
  border-radius: var(--bc-radius-kbd);
  background: rgba(0 0 0 / 0.12);
  font-size: var(--bc-text-eyebrow);
}
</style>
