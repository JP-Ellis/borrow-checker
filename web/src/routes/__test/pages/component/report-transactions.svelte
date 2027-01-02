<script lang="ts">
import { SvelteSet } from 'svelte/reactivity';
import type {
  ReportGroup,
  ReportItem,
  ReportTransactionGroups,
} from '#lib/api/generated/contract.ts';
import { startsOpen } from '#lib/reports/groups.ts';
import ReportTransactions from '#lib/reports/ReportTransactions.svelte';
import { amount } from '#lib/testing/accounts.ts';
import { accountsOf, provideEditing } from '#lib/testing/editing.ts';
import { transactionBlocks } from '#lib/testing/reports.ts';
import Specimen from '../../Specimen.svelte';

provideEditing();

const [PURCHASES, PAYMENT] = transactionBlocks() as [
  ReportTransactionGroups,
  ReportTransactionGroups,
];
const [ALEX, SAM, JOINT] = PURCHASES.groups as [ReportGroup, ReportGroup, ReportGroup];
const [HAIRCUT, CINEMA] = ALEX.items as [ReportItem, ReportItem];

const LONG = 'Wohnungsbaugenossenschaftsmitgliedsbeitrag';
const SHARED = { ...CINEMA, amount: amount('12.50') };

/** `item` with `fields` over its transaction. */
const edited = (item: ReportItem, fields: Partial<ReportItem['transaction']>): ReportItem => ({
  ...item,
  transaction: { ...item.transaction, ...fields },
});

const CASES: readonly {
  caption: string;
  block: ReportTransactionGroups;
  open: readonly string[];
  /** The transaction whose first row is pressed. */
  press?: string;
}[] = [
  {
    caption: 'a statement with two groups open, one closed and one empty',
    block: {
      title: null,
      groups: [
        ...PURCHASES.groups,
        { key: 'None', label: 'None', total: amount('0.00'), items: [] },
      ],
    },
    open: [ALEX.key, JOINT.key],
  },
  {
    caption: 'a purchase shared by two owners, with one editor open',
    block: {
      title: 'Shared purchases',
      groups: [
        { ...ALEX, total: amount('12.50'), items: [SHARED] },
        { ...SAM, total: amount('12.50'), items: [SHARED] },
      ],
    },
    open: [ALEX.key, SAM.key],
    press: SHARED.transaction.id,
  },
  {
    caption: 'a group that is alone, and an item without a figure',
    block: PAYMENT,
    open: startsOpen(PAYMENT.groups),
  },
  {
    caption: 'two years, a long label, a long description and a long note',
    block: {
      title: `Purchases of ${LONG}`,
      groups: [
        {
          key: 'long',
          label: `${LONG} and everything else that was paid for together`,
          total: amount('-1234567.89'),
          items: [
            {
              ...edited(HAIRCUT, { description: `${LONG} of the year` }),
              note: `no usable processed date, so it is placed by its transaction date: ${LONG}`,
            },
            edited(CINEMA, { date: '2027-01-02' }),
          ],
        },
        { key: 'no total', label: 'No total', total: null, items: [HAIRCUT] },
      ],
    },
    open: ['long'],
  },
];

const specimens = CASES.map(({ open, ...rest }) => ({ ...rest, open: new SvelteSet(open) }));

function toggle(open: SvelteSet<string>, key: string) {
  if (!open.delete(key)) open.add(key);
}

/** Presses the first row of the transaction `id`. */
function presses(id: string | undefined) {
  return (element: HTMLElement) => {
    element.querySelector<HTMLElement>(`[data-tx-id="${id}"]`)?.click();
  };
}
</script>

<div class="showcase">
  {#each specimens as { caption, block, open, press } (caption)}
    <Specimen {caption}>
      <div {@attach presses(press)}>
        <ReportTransactions
          {block}
          nodes={accountsOf(
            block.groups.flatMap(({ items }) => items.map(({ transaction }) => transaction)),
          )}
          {open}
          ontoggle={(key) => toggle(open, key)}
        />
      </div>
    </Specimen>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
}
</style>
