<script lang="ts">
import type {
  AccountRef,
  CommodityInfo,
  DecimalString,
  MetaEntryDto,
  MetaKeyDefDto,
  MetaValueDto,
} from '#lib/api/generated/contract.ts';
import MetaEditor from '#lib/components/MetaEditor.svelte';
import { emitRows, type MetaRow, rowsFromEntries } from '#lib/components/meta-rows.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { provideMetaKeys } from '#lib/stores/meta-keys.svelte.ts';
import { type MetaDraft, metaText } from '#lib/wasm.ts';

const ACCOUNTS: readonly AccountRef[] = [
  { id: 'checking', name: 'Assets :: Checking' },
  { id: 'groceries', name: 'Expenses :: Groceries' },
  { id: 'household', name: 'Expenses :: Household' },
];

/** Every key below but `shipment`, whose row is then untyped. */
let keys = $state.raw<readonly MetaKeyDefDto[]>([
  { key: 'payee', ty: 'text' },
  { key: 'invoice', ty: 'number' },
  { key: 'reimbursed', ty: 'boolean' },
  { key: 'cleared', ty: 'date' },
  { key: 'seen-at', ty: 'timestamp' },
  { key: 'budgeted', ty: 'amount' },
  { key: 'offset', ty: 'account' },
  { key: 'settled', ty: 'date' },
]);
provideMetaKeys({
  get list() {
    return keys;
  },
  add(key) {
    keys = [...keys, key];
  },
  refresh: () => {},
});

function currency(id: string, code: string, symbol: string, is_iso: boolean): CommodityInfo {
  return { id, code, symbol, is_iso, aliases: [], decimals: 2, symbol_after: false };
}
provideCurrencies({
  list: [currency('c1', 'AUD', 'A$', true), currency('c2', 'USD', 'US$', false)],
  refresh: () => {},
});

function entry(key: string, value: MetaValueDto, mismatched = false): MetaEntryDto {
  return { key, value, mismatched };
}

function added(uid: number, key: string, text: string): MetaRow {
  const draft: MetaDraft = {
    key,
    ty: 'text',
    text,
    boolean: false,
    commodity: 'AUD',
    account_id: '',
  };
  return { uid, source: null, draft };
}

let rows = $state.raw<readonly MetaRow[]>([
  ...rowsFromEntries([
    entry('payee', { text: 'Generic Grocer' }),
    entry('invoice', { number: '1502.50' as DecimalString }),
    entry('reimbursed', { boolean: true }),
    entry('cleared', { date: '2026-05-02' }),
    entry('seen-at', { timestamp: '1970-01-01T00:00:00Z' }),
    entry('budgeted', { amount: { value: '42.00' as DecimalString, currency_code: 'AUD' } }),
    entry('offset', { account: 'groceries' }),
    // A value the server could not fit to the key's type.
    entry('settled', { text: 'sometime in May' }, true),
    // An account that does not exist.
    entry('offset', { account: 'account_00000000000000000000000000' }),
    // A deleted account, whose path took the place of its id.
    entry('offset', { text: 'Expenses :: Retired Account' }),
    entry('shipment', { text: 'in transit' }),
  ]),
  added(99, '', 'orphaned value'),
  added(100, 'due date', 'next tuesday'),
]);
</script>

<div class="showcase">
  <MetaEditor
    {rows}
    onchange={(next) => {
      rows = next;
    }}
    accounts={ACCOUNTS}
    defaultCommodity="AUD"
  />
  <p>saves as:</p>
  <ul>
    {#each emitRows(rows) as { key, value }, i (i)}
      <li>{key} = {Object.keys(value)[0]} {metaText(value)}</li>
    {/each}
  </ul>
</div>

<style lang="scss">
.showcase {
  max-width: 52rem;
  padding: 1rem;
}

p,
ul {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-mute);
}

p { margin-top: 1rem; }
</style>
