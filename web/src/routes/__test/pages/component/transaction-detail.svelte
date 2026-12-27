<script lang="ts">
import type { ComponentProps } from 'svelte';
import type { Cost, IsoDate, Posting, Transaction } from '#lib/api/generated/contract.ts';
import { amount } from '#lib/testing/accounts.ts';
import { accountsOf, provideEditing } from '#lib/testing/editing.ts';
import { leg, payee, registerRow } from '#lib/testing/register.ts';
import DeleteGate from '#lib/transactions/DeleteGate.svelte';
import ReverseGate from '#lib/transactions/ReverseGate.svelte';
import TransactionDetail from '#lib/transactions/TransactionDetail.svelte';
import Specimen from '../../Specimen.svelte';

provideEditing();

const CHECKING = 'Assets :: Checking';
const GROCERIES = 'Expenses :: Groceries';

function transaction(postings: Posting[], fields: Partial<Transaction> = {}): Transaction {
  // Two transactions can post the same leg, so each posting is named by its place.
  const named = postings.map((posting, i) => ({ ...posting, id: `p${i}` }));
  return registerRow({ id: 't', postings: named, metadata: payee('Generic Grocer'), ...fields })
    .transaction;
}

/** `account` with no amount of its own, where the server worked out `values`. */
function blank(account: string, ...values: ReturnType<typeof amount>[]): Posting {
  return { ...leg(account, '0'), amount: { Derived: values } };
}

function spread(spread_from: IsoDate, spread_until: IsoDate): Partial<Posting> {
  return { spread_from, spread_until };
}

const PAIR = [leg(CHECKING, '-84.20'), leg(GROCERIES, '84.20')];
const LOT: Cost = {
  basis: { per_unit: amount('105.00') },
  date: '2026-01-15',
  label: 'lot-a',
};

interface Case {
  caption: string;
  transaction: Transaction;
  matched?: readonly string[];
  /** Buttons to press once it is on screen, by their text. */
  press?: readonly string[];
}

const CASES: readonly Case[] = [
  {
    caption: 'balanced, with tags on the transaction and on a leg',
    transaction: transaction(
      [leg(CHECKING, '-84.20'), { ...leg(GROCERIES, '84.20'), tags: [{ id: 'me', path: 'me' }] }],
      { description: 'Weekly shop', tags: [{ id: 'shared', path: 'shared' }] },
    ),
  },
  {
    caption: 'unbalanced and flagged',
    transaction: transaction([leg(CHECKING, '-84.20'), leg(GROCERIES, '80.00')], {
      balanced: false,
      reconciliation: 'Flagged',
    }),
  },
  {
    caption: 'a blank leg in two commodities',
    transaction: transaction([
      leg(CHECKING, '84.20'),
      leg('Assets :: Travel card', '10.00', 'USD'),
      blank('Equity :: Exchange', amount('-84.20'), amount('-10.00', 'USD')),
    ]),
  },
  {
    caption: 'a filter that matched one of three legs',
    transaction: transaction([
      leg(CHECKING, '-120.00'),
      leg('Expenses :: Dining', '80.00'),
      leg(GROCERIES, '40.00'),
    ]),
    matched: ['p1'],
  },
  {
    caption: 'spreads: from the transaction date, and from another',
    transaction: transaction([
      leg(CHECKING, '-300.00'),
      { ...leg('Expenses :: Insurance', '200.00'), ...spread('2026-04-30', '2026-07-29') },
      { ...leg('Expenses :: Rates', '100.00'), ...spread('2026-01-01', '2026-06-30') },
    ]),
  },
  {
    caption: 'a price and a costed lot',
    transaction: transaction([
      {
        ...leg('Assets :: Travel card', '4.00', 'USD'),
        price: { total: amount('6.37') },
      },
      { ...leg('Assets :: Shares', '2', 'ACME'), cost: LOT },
      blank(CHECKING, amount('-216.37')),
    ]),
  },
  {
    caption: 'metadata on a leg, and an entry that needs repair',
    transaction: transaction(
      [leg(CHECKING, '-84.20'), { ...leg(GROCERIES, '84.20'), metadata: payee('Till 4') }],
      {
        metadata: [
          ...payee('Generic Grocer'),
          { key: 'invoice', value: { text: 'not a number' }, mismatched: true },
          { key: 'offset', value: { account: CHECKING }, mismatched: false },
        ],
      },
    ),
  },
  {
    caption: 'unsaved changes',
    transaction: transaction(PAIR),
    press: ['reconciled'],
  },
  {
    caption: 'two blank legs, which cannot be saved',
    transaction: transaction(PAIR),
    press: ['+ posting', '+ posting'],
  },
  {
    caption: 'a leg with no account, which a save refuses',
    transaction: transaction(PAIR),
    press: ['+ posting', 'Save'],
  },
  {
    caption: 'open cost and spread editors',
    transaction: transaction(PAIR),
    press: ['{ cost', '↳ spread'],
  },
];
const ANSWERS = { busy: false, onconfirm: () => {}, oncancel: () => {} };
const DELETES: readonly (ComponentProps<typeof DeleteGate> & { caption: string })[] = [
  {
    caption: 'entered by hand',
    provenance: { rows: 0, accounts: [] },
    reconciled: false,
    dirty: false,
    ...ANSWERS,
  },
  {
    caption: 'imported, reconciled, with unsaved edits',
    provenance: { rows: 2, accounts: ['Assets:Checking', 'Expenses:Groceries'] },
    reconciled: true,
    dirty: true,
    ...ANSWERS,
  },
  {
    caption: 'import history unread',
    provenance: 'failed',
    reconciled: false,
    dirty: false,
    ...ANSWERS,
  },
];
const REVERSES: readonly (ComponentProps<typeof ReverseGate> & { caption: string })[] = [
  { caption: 'checking', date: '2026-04-30', reversed: undefined, dirty: false, ...ANSWERS },
  { caption: 'already reversed', date: '2026-04-30', reversed: true, dirty: true, ...ANSWERS },
  { caption: 'check failed', date: '2026-04-30', reversed: 'failed', dirty: false, ...ANSWERS },
];
const NODES = accountsOf(CASES.map(({ transaction }) => transaction));

/** Presses each button of `texts` in turn, the first with that text. */
function presses(texts: readonly string[] = []) {
  return (element: HTMLElement) => {
    void (async () => {
      for (const text of texts) {
        const buttons = [...element.querySelectorAll('button')];
        buttons.find((button) => button.textContent.trim() === text)?.click();
        await new Promise(requestAnimationFrame);
      }
    })();
  };
}
</script>

<div class="showcase">
  {#each CASES as { caption, transaction, matched = [], press } (caption)}
    <Specimen {caption}>
      <div {@attach presses(press)}>
        <TransactionDetail {transaction} nodes={NODES} {matched} />
      </div>
    </Specimen>
  {/each}
  {#each DELETES as { caption, ...gate } (caption)}
    <Specimen caption={`delete: ${caption}`}>
      <div class="gate"><DeleteGate {...gate} /></div>
    </Specimen>
  {/each}
  {#each REVERSES as { caption, ...gate } (caption)}
    <Specimen caption={`reverse: ${caption}`}>
      <div class="gate"><ReverseGate {...gate} /></div>
    </Specimen>
  {/each}
</div>

<style lang="scss">
/* As the panel lays its confirmation out. */
.gate {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--bc-space-2);
  padding: var(--bc-space-5) var(--bc-space-7);
  background: var(--bc-surface);
  font-size: var(--bc-text-body);
}

.showcase {
  display: flex;
  flex-direction: column;
  gap: 24px;
  padding: 24px;
}
</style>
