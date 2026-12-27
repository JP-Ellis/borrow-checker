<script lang="ts">
import CloseWarnings from '#lib/account-lifecycle/CloseWarnings.svelte';
import LifecyclePanel from '#lib/account-lifecycle/LifecyclePanel.svelte';
import type { Preview } from '#lib/account-lifecycle/preview.ts';
import type { ClosePreviewDto } from '#lib/api/generated/contract.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import Specimen from '../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });

const JAR = { id: 'a', name: 'Assets :: Coin Jar' };
const SPARE = { id: 'b', name: 'Assets :: Coin Jar :: Spare' };
const TRAVEL = { id: 'c', name: 'Assets :: Coin Jar :: Travel' };

const CLOSE: ClosePreviewDto = {
  cascade: [SPARE, TRAVEL],
  balances: [
    [JAR, [amount('120.50'), amount('-30.00', 'USD')]],
    [TRAVEL, [amount('5.00')]],
  ],
  postings_after: 3,
};

const IDLE = { busy: false, error: undefined };
const PANELS: readonly {
  caption: string;
  action: 'close' | 'archive';
  preview: Preview;
  close?: ClosePreviewDto;
  write?: { busy: boolean; error: string | undefined };
}[] = [
  {
    caption: 'close: cascade, balances, late postings',
    action: 'close',
    preview: { state: 'ready', cascade: CLOSE.cascade },
    close: CLOSE,
  },
  {
    caption: 'close: nothing to warn about',
    action: 'close',
    preview: { state: 'ready', cascade: [] },
  },
  { caption: 'archive: cascade', action: 'archive', preview: { state: 'ready', cascade: [SPARE] } },
  { caption: 'archive: loading', action: 'archive', preview: { state: 'loading' } },
  {
    caption: 'archive: preview failed',
    action: 'archive',
    preview: { state: 'failed', message: 'internal error: preview offline' },
  },
  {
    caption: 'archive: the write failed',
    action: 'archive',
    preview: { state: 'ready', cascade: [] },
    write: { busy: false, error: 'account is already archived' },
  },
];
</script>

<div class="showcase">
  {#each PANELS as { caption, action, preview, close, write = IDLE } (caption)}
    <Specimen {caption}>
      <LifecyclePanel {action} {preview} {write} onconfirm={() => {}}>
        {#snippet warnings()}
          {#if close}
            <CloseWarnings preview={close} on="2026-10-31" />
          {/if}
        {/snippet}
      </LifecyclePanel>
    </Specimen>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 24px;
  max-width: 720px;
  padding: 24px;
}
</style>
