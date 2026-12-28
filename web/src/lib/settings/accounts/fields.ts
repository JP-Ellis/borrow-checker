/** What the boxes of an account row hold, and the write they make. */
import {
  type AccountDetail,
  type AccountPatchDto,
  type AccountType,
  type AcquisitionDto,
  type Amount,
  type CommodityInfo,
  type CreateAccountArgs,
  type DecimalString,
  type DepreciationPolicyDto,
  decimalString,
  type IsoDate,
  type TagInfo,
} from '#lib/api/generated/contract.ts';
import { compareDecimals, markedText, parseAmount } from '#lib/wasm.ts';

export type Policy = DepreciationPolicyDto['type'];

export interface AccountFields {
  /** `null` until a new account has a parent or a type. A saved one is fixed. */
  account_type: AccountType | null;
  name: string;
  /** `null` for the top level. */
  parent_id: string | null;
  description: string;
  tags: readonly TagInfo[];
  /** The first is the default. */
  commodity_codes: readonly string[];
  opened_on: IsoDate | null;
  /** Shown only on a closed account. */
  closed_on: IsoDate | null;
  acquired: IsoDate | null;
  /** An amount as typed. A bare number is in the account's default currency. */
  cost: string;
  policy: Policy | null;
  /** Shown only for a policy that has one. */
  rate: string;
}

/** What reading and writing a cost depend on. */
export interface Money {
  currencies: readonly CommodityInfo[];
  /** The currency of a cost on an account that names no commodity. */
  display: string;
}

/** A box's value, or why its text is refused. */
export type Read<T> = { value: T; error?: never } | { value?: never; error: string };

/** What an account's edits come to. */
export type Change =
  | { state: 'none' }
  /** A box holds text that is refused, so nothing can be sent. */
  | { state: 'refused' }
  | { state: 'ready'; patch: AccountPatchDto };

export const BLANK_FIELDS: AccountFields = {
  account_type: null,
  name: '',
  parent_id: null,
  description: '',
  tags: [],
  commodity_codes: [],
  opened_on: null,
  closed_on: null,
  acquired: null,
  cost: '',
  policy: null,
  rate: '0',
};

const NO_RECORD: AcquisitionDto = { date: null, cost: null, depreciation_policy: null };
const ASSET_FIELDS = ['acquired', 'cost', 'policy', 'rate'] as const;

/** The boxes of a saved account that nobody has edited. */
export function fieldsOf(account: AccountDetail, { currencies }: Money): AccountFields {
  const { date, cost, depreciation_policy: policy } = account.acquisition ?? NO_RECORD;
  return {
    account_type: account.account_type,
    name: account.name,
    parent_id: account.parent_id,
    description: account.description ?? '',
    tags: account.tags,
    commodity_codes: account.commodity_codes,
    opened_on: account.opened_on,
    closed_on: account.closed_on,
    acquired: date,
    cost: cost === null ? '' : markedText(cost, currencies),
    policy: policy?.type ?? null,
    rate: rateOf(policy) ?? BLANK_FIELDS.rate,
  };
}

// MARK: Reading

/**
 * Reads a cost. A bare number is in the account's default currency, or the
 * display currency when the account names none. The text of the `stored` cost
 * is not read again.
 */
export function readCost(
  text: string,
  codes: readonly string[],
  { currencies, display }: Money,
  stored: Amount | null = null,
): Read<Amount | null> {
  if (text.trim() === '') return { value: null };
  if (stored !== null && text === markedText(stored, currencies)) return { value: stored };
  const parsed = parseAmount(text, codes[0] ?? display, currencies);
  return 'error' in parsed ? { error: parsed.error } : { value: parsed.amount };
}

/** Reads an annual rate, a fraction such as `0.25`. */
export function readRate(text: string): Read<DecimalString> {
  const value = decimalString(text.trim().replace(/^(-?)\./, '$10.'));
  if (value !== null) return { value };
  return {
    error: text.trim() === '' ? 'enter an annual rate' : `“${text.trim()}” is not a number`,
  };
}

export function hasRate(policy: Policy | null): boolean {
  return policy === 'straight_line' || policy === 'declining_balance';
}

/** The acquisition record the boxes hold, or `null` when one is refused. */
function readAcquisition(
  fields: AccountFields,
  money: Money,
  stored: AcquisitionDto = NO_RECORD,
): AcquisitionDto | null {
  const cost = readCost(fields.cost, fields.commodity_codes, money, stored.cost);
  if (cost.error !== undefined) return null;
  const record = { date: fields.acquired, cost: cost.value };
  const { policy: type } = fields;
  if (type === null || type === 'none') {
    return { ...record, depreciation_policy: type && { type } };
  }
  const rate = readRate(fields.rate);
  if (rate.error !== undefined) return null;
  return { ...record, depreciation_policy: { type, annual_rate: rate.value } };
}

// MARK: Writing

/**
 * What `edits` change in `stored`. A name or description counts without its
 * outer spaces, and tags in any order. The server replaces the whole
 * acquisition record, so a change to one part sends every part.
 */
export function changeOf(
  stored: AccountDetail,
  edits: Partial<AccountFields>,
  money: Money,
): Change {
  const fields = { ...fieldsOf(stored, money), ...edits };
  const patch: AccountPatchDto = {};
  const name = fields.name.trim();
  if (name !== stored.name) patch.name = name;
  if (fields.parent_id !== stored.parent_id) patch.parent_id = fields.parent_id;
  const description = fields.description.trim();
  if (description !== (stored.description ?? '')) patch.description = description || null;
  const tags = fields.tags.map(({ id }) => id);
  if (
    !sameSet(
      tags,
      stored.tags.map(({ id }) => id),
    )
  )
    patch.tag_ids = tags;
  const codes = fields.commodity_codes;
  if (codes.join('\n') !== stored.commodity_codes.join('\n')) patch.commodity_codes = [...codes];
  if (fields.opened_on !== stored.opened_on) patch.opened_on = fields.opened_on;
  // Only `reopen_account` clears a closing date.
  if (stored.closed_on !== null && fields.closed_on !== null) {
    if (fields.closed_on !== stored.closed_on) patch.closed_on = fields.closed_on;
  }
  if (stored.account_type === 'Asset' && ASSET_FIELDS.some((field) => field in edits)) {
    const before = stored.acquisition ?? NO_RECORD;
    const after = readAcquisition(fields, money, before);
    if (after === null) return { state: 'refused' };
    if (!sameRecord(before, after)) patch.acquisition = after;
  }
  return Object.keys(patch).length === 0 ? { state: 'none' } : { state: 'ready', patch };
}

/** What a new account still needs from the user, or `null`. */
export function missing({ name, account_type }: AccountFields): string | null {
  if (name.trim() === '') return 'name is required';
  return account_type === null ? 'pick a parent or a type' : null;
}

/** The request that creates an account, or `null` while it cannot be sent. */
export function createArgs(fields: AccountFields, money: Money): CreateAccountArgs | null {
  const { account_type } = fields;
  if (account_type === null || missing(fields) !== null) return null;
  // The boxes show only on an asset. Another type leaves what they held.
  const record = account_type === 'Asset' ? readAcquisition(fields, money) : NO_RECORD;
  if (record === null) return null;
  return {
    name: fields.name.trim(),
    parent_id: fields.parent_id,
    account_type,
    description: fields.description.trim() || null,
    commodity_codes: [...fields.commodity_codes],
    tag_ids: fields.tags.map(({ id }) => id),
    opened_on: fields.opened_on,
    acquisition: sameRecord(record, NO_RECORD) ? null : record,
  };
}

/** The part of `now` that was edited after `sent` went to the server. */
export function editedSince(
  sent: Partial<AccountFields>,
  now: Partial<AccountFields>,
): Partial<AccountFields> {
  return Object.fromEntries(
    Object.entries(now).filter(([field, value]) => sent[field as keyof AccountFields] !== value),
  );
}

// MARK: Comparing

function sameSet(a: readonly string[], b: readonly string[]): boolean {
  return new Set(a).size === new Set(b).size && a.every((id) => b.includes(id));
}

function rateOf(policy: DepreciationPolicyDto | null): DecimalString | null {
  return policy !== null && 'annual_rate' in policy ? policy.annual_rate : null;
}

function sameRecord(a: AcquisitionDto, b: AcquisitionDto): boolean {
  return (
    a.date === b.date &&
    sameAmount(a.cost, b.cost) &&
    a.depreciation_policy?.type === b.depreciation_policy?.type &&
    sameDecimal(rateOf(a.depreciation_policy), rateOf(b.depreciation_policy))
  );
}

function sameAmount(a: Amount | null, b: Amount | null): boolean {
  return a?.currency_code === b?.currency_code && sameDecimal(a?.value ?? null, b?.value ?? null);
}

function sameDecimal(a: DecimalString | null, b: DecimalString | null): boolean {
  return a === null || b === null ? a === b : compareDecimals(a, b) === 0;
}
