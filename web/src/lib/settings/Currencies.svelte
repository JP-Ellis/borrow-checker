<script lang="ts">
import type { CommodityInfo } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import SkeletonBar from '#lib/components/SkeletonBar.svelte';
import type { Resource } from '#lib/resource.svelte.ts';
import CurrencyRow from './CurrencyRow.svelte';
import type { CurrencyDrafts } from './currency-drafts.svelte.ts';
import SaveBar from './SaveBar.svelte';

interface Props {
  currencies: Pick<Resource<unknown, CommodityInfo[]>, 'value' | 'error'>;
  /** The staged edits of `currencies`. */
  drafts: CurrencyDrafts;
}

/** The currency registry. Edits are staged until Save. */
const { currencies, drafts }: Props = $props();

const SKELETON_ROWS = [0, 1, 2];
const SKELETON_WIDTHS = ['3rem', '2rem', '5rem', '1rem', '1rem', '1rem', '1rem'];
const { count, conflict } = $derived(drafts);
</script>

<SaveBar
  name="currency"
  open={count > 0}
  saving={drafts.saving}
  blocked={conflict !== null}
  onsave={() => drafts.save()}
  ondiscard={() => drafts.discard()}
>
  <span class="count" aria-live="polite">
    {count === 1 ? '1 unsaved change' : `${count} unsaved changes`}
  </span>
  <span class="conflict" data-testid="currency-conflict" aria-live="polite"
    >{#if conflict !== null}
      “{conflict.marker}” maps to both {conflict.codes[0]} and {conflict.codes[1]}
    {/if}</span
  >
</SaveBar>

<div class="panel">
  <h1>Currencies</h1>
  <p class="intro">
    Known currencies for this ledger. Every field is editable — changes are staged until you save.
  </p>

  {#if drafts.failures.length > 0}
    <div class="banners" data-testid="currency-banner">
      {#each drafts.failures as message, i (i)}
        <ErrorBanner {message} />
      {/each}
    </div>
  {/if}
  {#if currencies.error}
    <div class="banners">
      <ErrorBanner message={`Error loading currencies: ${currencies.error.message}`} />
    </div>
  {/if}

  <!-- A failed reload leaves the list it had, so no staged edit goes with it. -->
  {#if currencies.value !== undefined || !currencies.error}
    <fieldset disabled={drafts.saving}>
      <div class="scroll">
        <table>
          <thead>
            <tr>
              <th>Code</th>
              <th>Symbol</th>
              <th>Aliases</th>
              <th class="flag">Decimals</th>
              <th class="flag">ISO</th>
              <th class="flag">Sym after</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            {#if currencies.value === undefined}
              {#each SKELETON_ROWS as skeleton (skeleton)}
                <tr>
                  {#each SKELETON_WIDTHS as width, i (i)}
                    <td><SkeletonBar {width} /></td>
                  {/each}
                </tr>
              {/each}
            {:else}
              {#each drafts.rows as row (row.key)}
                <CurrencyRow {row} {drafts} />
              {/each}
            {/if}
          </tbody>
        </table>
      </div>

      <button
        type="button"
        data-testid="currency-add"
        disabled={currencies.value === undefined}
        onclick={() => drafts.add()}
      >
        + add currency
      </button>
    </fieldset>
  {/if}

  <p class="hint">
    Codes are immutable once saved. Every marker — code · symbol · alias — must be unique; a
    collision blocks save. A referenced currency can’t be deleted.
  </p>
</div>

<style lang="scss">
@use 'settings';

.count {
  font-family: var(--bc-font-mono);
  font-weight: 600;
  color: var(--bc-ink);
  font-size: var(--bc-text-label);
}

.conflict {
  font-family: var(--bc-font-mono);
  color: var(--bc-bad);
  font-size: var(--bc-text-caption);
}

.panel { @include settings.panel; }
h1 { @include settings.title; }
.intro { @include settings.intro; }

.banners {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-2);
  margin-block-end: var(--bc-space-4);
}

fieldset {
  min-width: 0;
  margin: 0;
  padding: 0;
  border: none;
}

/* Seven columns are wider than a phone. */
.scroll { overflow-x: auto; }

table {
  width: 100%;
  border-collapse: collapse;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
}

th {
  text-align: start;
  font-weight: 500;
  color: var(--bc-ink-dim);
  font-size: var(--bc-text-eyebrow);
  text-transform: uppercase;
  letter-spacing: 0.05em;
  padding: 0 var(--bc-space-2) var(--bc-space-2);
  border-bottom: 1px solid var(--bc-border);
}

td { padding: var(--bc-space-2); }
.flag { text-align: center; }
button { @include settings.add-button; }

.hint {
  color: var(--bc-ink-dim);
  font-size: var(--bc-text-caption);
  font-family: var(--bc-font-mono);
  margin-top: var(--bc-space-5);
  line-height: 1.6;
}
</style>
