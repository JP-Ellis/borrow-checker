/**
 * A transaction as its form holds it: text that may not parse yet, and beside
 * each leg the posting it came from.
 */
import type {
  AccountRef,
  Amount,
  EditPosting,
  EditTransaction,
  IsoDate,
  NewTransaction,
  Posting,
  Quote,
  Reconciliation,
  TagInfo,
  Transaction,
} from '#lib/api/generated/contract.ts';
import {
  emitRows,
  insertBlank,
  isEmpty,
  type MetaRow,
  rowKey,
  rowsFromEntries,
} from '#lib/components/meta-rows.ts';
import { isIsoDate } from '#lib/period.ts';
import {
  type BalanceState,
  type CostDraft,
  costDraft,
  legText,
  metaText,
  type SettledLeg,
} from '#lib/wasm.ts';
import { derivedAmounts, storedAmount } from './amounts.ts';

export interface DraftLeg {
  /** Unique in its draft. */
  uid: number;
  /** The posting it was loaded from, or `null` for a leg added here. */
  source: Posting | null;
  /** The account last chosen. */
  account: AccountRef | null;
  /** What the account box holds. It differs from the account's name until the user picks one. */
  accountText: string;
  /** Blank leaves the amount to be inferred. */
  amount: string;
  /** The currency of a number typed without a marker; blank requires one. */
  currency: string;
  /** A blank basis is no cost. */
  cost: CostDraft;
  /** Blank, or a date as typed. Both ends are blank for no spread. */
  spreadFrom: string;
  spreadUntil: string;
  tags: readonly TagInfo[];
  metadata: readonly MetaRow[];
}

export interface TransactionDraft {
  date: string;
  description: string;
  reconciliation: Reconciliation;
  tags: readonly TagInfo[];
  metadata: readonly MetaRow[];
  legs: readonly DraftLeg[];
}

export const NO_COST: CostDraft = { is_total: false, basis: '', date: '', label: '' };

// MARK: Loading

/** The draft of a stored transaction, with nothing changed. */
export function draftOf(transaction: Transaction): TransactionDraft {
  const { date, description, reconciliation, tags, metadata, postings } = transaction;
  return {
    date,
    description,
    reconciliation,
    tags,
    metadata: rowsFromEntries(metadata),
    legs: postings.map((source, uid) => ({
      uid,
      source,
      account: source.account,
      accountText: source.account.name,
      ...storedTexts(source),
      currency: storedAmount(source.amount)?.currency_code ?? '',
      tags: source.tags,
      metadata: rowsFromEntries(source.metadata),
    })),
  };
}

/** The boxes of a leg that nobody has touched. */
function storedTexts(
  posting: Posting,
): Pick<DraftLeg, 'amount' | 'cost' | 'spreadFrom' | 'spreadUntil'> {
  const stored = storedAmount(posting.amount);
  return {
    amount: stored === null ? '' : legText(stored, posting.price),
    cost: posting.cost === null ? NO_COST : costDraft(posting.cost),
    spreadFrom: posting.spread_from ?? '',
    spreadUntil: posting.spread_until ?? '',
  };
}

export function blankLeg(uid: number, currency: string): DraftLeg {
  return {
    uid,
    source: null,
    account: null,
    accountText: '',
    amount: '',
    currency,
    cost: NO_COST,
    spreadFrom: '',
    spreadUntil: '',
    tags: [],
    metadata: [],
  };
}

/**
 * The draft of a new transaction: a payee to fill in and two blank legs. The
 * first is on `account`, if there is one, and starts in `currency`.
 */
export function newDraft(
  account: AccountRef | null,
  currency: string,
  date: IsoDate,
): TransactionDraft {
  const { rows } = insertBlank([], currency);
  return {
    date,
    description: '',
    reconciliation: 'Unreconciled',
    tags: [],
    metadata: rows.map((row) =>
      row.draft === null ? row : { ...row, draft: { ...row.draft, key: 'payee' } },
    ),
    legs: [
      { ...blankLeg(0, currency), account, accountText: account?.name ?? '' },
      blankLeg(1, ''),
    ],
  };
}

/** A uid that no leg of `legs` has. */
export function nextUid(legs: readonly DraftLeg[]): number {
  return Math.max(-1, ...legs.map(({ uid }) => uid)) + 1;
}

/** The currency of the first leg with an amount, which a new leg starts in. */
export function defaultCurrency(legs: readonly DraftLeg[]): string {
  return legs.find((leg) => !isBlank(leg.amount))?.currency ?? '';
}

/**
 * `next` with the uids of `before`, so the boxes on screen stay the same
 * elements. A leg matches by its posting's id. One that `before` added matches
 * the new posting in its place.
 */
export function carryUids(before: TransactionDraft, next: TransactionDraft): TransactionDraft {
  const stored = new Map(before.legs.map((leg) => [leg.source?.id, leg]));
  let fresh = nextUid(before.legs);
  const legs = next.legs.map((leg, i) => {
    const added = before.legs[i]?.source === null ? before.legs[i] : undefined;
    const match = stored.get(leg.source?.id) ?? added;
    if (match === undefined) return { ...leg, uid: fresh++ };
    return { ...leg, uid: match.uid, metadata: carryRowUids(match.metadata, leg.metadata) };
  });
  return { ...next, legs, metadata: carryRowUids(before.metadata, next.metadata) };
}

/**
 * `draft` with each leg on the posting that the save of `submitted` stored it
 * as. `saved` must hold the content of `submitted`, leg for leg.
 */
export function onSavedLegs(
  draft: TransactionDraft,
  submitted: TransactionDraft,
  saved: Transaction,
): TransactionDraft {
  const stored = new Map(submitted.legs.map(({ uid }, i) => [uid, saved.postings[i]]));
  const legs = draft.legs.map((leg) => ({ ...leg, source: stored.get(leg.uid) ?? leg.source }));
  return { ...draft, legs };
}

function carryRowUids(before: readonly MetaRow[], next: readonly MetaRow[]): readonly MetaRow[] {
  if (before.length !== next.length) return next;
  return next.map((row, i) => ({ ...row, uid: before[i]?.uid ?? row.uid }));
}

// MARK: Saving

/** What a save sends, apart from the id. */
export type DraftContent = Omit<EditTransaction, 'id'>;

/** What creates a transaction with `content`, whose legs are all new. */
export function creationOf({ postings, ...content }: DraftContent): NewTransaction {
  return { ...content, postings: postings.map(({ id: _, ...posting }) => posting) };
}

/** The accounts that `content` posts to, in leg order. */
export function accountsOf({ postings }: DraftContent): string[] {
  return postings.map(({ account_id }) => account_id);
}

/** The stored transaction, as a save names the copy that it changes. */
export function baseOf(transaction: Transaction): EditTransaction {
  const { id, date, description, metadata, reconciliation, tags, postings } = transaction;
  return {
    id,
    date,
    description,
    metadata,
    reconciliation,
    tags,
    postings: postings.map(({ id, account, amount, ...rest }) => ({
      ...rest,
      id,
      account_id: account.id,
      amount: storedAmount(amount),
    })),
  };
}

/**
 * What to save, or why the draft cannot be saved. `settled` is what its legs
 * read as. A box left as it was loaded saves the stored value itself, so
 * nothing is read back from its text.
 */
export function readDraft(
  draft: TransactionDraft,
  settled: readonly SettledLeg[],
): { content: DraftContent } | { problem: string } {
  const date = draft.date.trim();
  if (!isIsoDate(date)) return { problem: `invalid date: "${date}". Write it as YYYY-MM-DD.` };
  const typed = typedField(draft.metadata);
  if (typed !== null) return { problem: typed };

  const postings: EditPosting[] = [];
  for (const [i, leg] of draft.legs.entries()) {
    const reading = settled[i];
    const read = reading === undefined ? 'its amount was not read' : readLeg(leg, reading);
    if (typeof read === 'string') return { problem: `${legName(leg, i)}: ${read}` };
    postings.push(read);
  }
  if (postings.filter(({ amount }) => amount === null).length > 1) {
    return { problem: 'more than one leg has a blank amount' };
  }
  const { description, reconciliation, tags, metadata } = draft;
  return {
    content: {
      date: date as IsoDate,
      description,
      metadata: emitRows(metadata),
      reconciliation,
      tags: [...tags],
      postings,
    },
  };
}

function legName({ account }: DraftLeg, index: number): string {
  return account === null ? `Leg ${index + 1}` : `Leg ${index + 1} (${account.name})`;
}

/** The posting to save, or what is wrong with the leg. */
function readLeg(leg: DraftLeg, reading: SettledLeg): EditPosting | string {
  const { account, source } = leg;
  const unpicked = accountProblem(leg);
  if (unpicked !== null) return unpicked;
  if (account === null) return 'no account';
  if (reading.state === 'invalid') {
    return reading.field === 'cost' ? `cost: ${reading.error}` : reading.error;
  }
  const spread = spreadProblem(leg);
  if (spread !== null) return `spread: ${spread}`;
  const typed = typedField(leg.metadata);
  if (typed !== null) return typed;

  const stored = source === null ? null : { ...source, ...storedTexts(source) };
  const keepsAmount = source !== null && stored?.amount === leg.amount;
  const keepsCost = source !== null && sameCost(stored?.cost, leg.cost);
  const typedAmount = reading.state === 'stated' ? reading : { amount: null, price: null };
  return {
    id: source?.id ?? null,
    account_id: account.id,
    amount: keepsAmount ? storedAmount(source.amount) : typedAmount.amount,
    price: keepsAmount ? source.price : typedAmount.price,
    cost: keepsCost ? source.cost : reading.cost,
    metadata: emitRows(leg.metadata),
    tags: [...leg.tags],
    spread_from: (leg.spreadFrom.trim() || null) as IsoDate | null,
    spread_until: (leg.spreadUntil.trim() || null) as IsoDate | null,
  };
}

function sameCost(a: CostDraft | undefined, b: CostDraft): boolean {
  if (a === undefined) return false;
  return (
    a.is_total === b.is_total && a.basis === b.basis && a.date === b.date && a.label === b.label
  );
}

// MARK: Problems

/** Why the leg's account cannot be saved: its box holds text that is no choice. */
function accountProblem({ account, accountText }: DraftLeg): string | null {
  if (accountText === (account?.name ?? '')) return null;
  return account !== null || !isBlank(accountText) ? unpickedText(accountText, account) : null;
}

function unpickedText(text: string, account: AccountRef | null): string {
  const what = isBlank(text)
    ? 'the account was cleared and no other chosen'
    : `"${text}" was typed but not chosen`;
  const back = account === null ? '' : ', or press Escape in the box to get the old one back';
  return `${what}. Choose an account from the list${back}.`;
}

/** The first metadata row with an account typed and not chosen. */
function typedField(rows: readonly MetaRow[]): string | null {
  const row = rows.find(({ typed }) => typed !== undefined);
  if (row?.typed === undefined) return null;
  const what = isBlank(row.typed)
    ? 'the account was cleared and no other chosen'
    : `"${row.typed}" was typed but not chosen`;
  return `field "${rowKey(row)}": ${what}. Choose an account from the list, or press Escape in the box.`;
}

/** What is wrong with the leg's spread as typed. The stored one is never wrong. */
export function spreadProblem({ source, spreadFrom, spreadUntil }: DraftLeg): string | null {
  const [from, until] = [spreadFrom.trim(), spreadUntil.trim()];
  if (from === (source?.spread_from ?? '') && until === (source?.spread_until ?? '')) return null;
  if (from === '' && until === '') return null;
  if (from === '' || until === '') return 'it needs a first and a last day';
  const wrong = [from, until].find((date) => !isIsoDate(date));
  return wrong === undefined ? null : `"${wrong}" is not a date. Write it as YYYY-MM-DD.`;
}

/** Whether legs that balance to `state` have no transaction to stand for them. */
export function cannotSave({ state }: BalanceState): boolean {
  return state === 'ambiguous' || state === 'invalid' || state === 'empty';
}

// MARK: Comparing

/**
 * Equal for two drafts with the same content. Uids do not count, nor does a
 * metadata row that is still empty.
 */
export function draftKey(draft: TransactionDraft): string {
  return JSON.stringify([
    draft.date,
    draft.description,
    draft.reconciliation,
    ids(draft.tags),
    rowsKey(draft.metadata),
    draft.legs.map((leg) => [
      leg.source?.id ?? null,
      leg.account?.id ?? null,
      leg.accountText === (leg.account?.name ?? '') ? null : leg.accountText,
      leg.amount,
      isBlank(leg.cost.basis)
        ? null
        : [leg.cost.is_total, leg.cost.basis, leg.cost.date, leg.cost.label],
      leg.spreadFrom,
      leg.spreadUntil,
      ids(leg.tags),
      rowsKey(leg.metadata),
    ]),
  ]);
}

function rowsKey(rows: readonly MetaRow[]): unknown {
  return rows
    .filter((row) => !isEmpty(row) || row.typed !== undefined)
    .map((row) => {
      const [entry] = emitRows([row]);
      // A row that saves nothing yet still holds what the user typed.
      const content = entry ? [entry.key, entry.value, entry.mismatched] : row.draft;
      return [content, row.typed ?? null];
    });
}

/**
 * Equal for two copies with the same stored content. Names, ids, the status
 * and repair flags do not count, since a save sends none of them as content.
 */
export function contentKey(copy: DraftContent): string {
  return JSON.stringify([
    copy.date,
    copy.description,
    ids(copy.tags),
    copy.metadata.map(({ key, value }) => [key, metaText(value)]),
    copy.postings.map((posting) => [
      posting.account_id,
      posting.amount && moneyKey(posting.amount),
      posting.price && quoteKey(posting.price),
      posting.cost && [quoteKey(posting.cost.basis), posting.cost.date, posting.cost.label],
      posting.spread_from,
      posting.spread_until,
      ids(posting.tags),
      posting.metadata.map(({ key, value }) => [key, metaText(value)]),
    ]),
  ]);
}

function quoteKey(quote: Quote): unknown {
  return 'per_unit' in quote ? ['@', moneyKey(quote.per_unit)] : ['@@', moneyKey(quote.total)];
}

/** `1.50` and `1.5` are one amount. */
function moneyKey({ value, currency_code }: Amount): string {
  const digits = value.includes('.') ? value.replace(/\.?0+$/, '') : value;
  return `${digits} ${currency_code}`;
}

function ids(tags: readonly TagInfo[]): string[] {
  return tags.map(({ id }) => id).sort();
}

// MARK: Inferred amounts

/**
 * The amounts a blank leg stands for, one per commodity. The server's own
 * figure holds until the draft changes, and then what the legs leave over.
 */
export function ghostAmounts(
  leg: DraftLeg,
  dirty: boolean,
  balance: BalanceState,
): readonly Amount[] {
  if (!isBlank(leg.amount)) return [];
  if (!dirty) return leg.source === null ? [] : derivedAmounts(leg.source.amount);
  return balance.state === 'inferred' ? balance.remainder : [];
}

function isBlank(text: string): boolean {
  return text.trim() === '';
}
