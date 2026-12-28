import type {
  AccountDetail,
  AccountNode,
  AccountStats,
  Amount,
} from '#lib/api/generated/contract.ts';
import { decimalString } from '#lib/api/generated/contract.ts';

/** An amount for tests and QA pages. Throws for text that is not a decimal. */
export function amount(text: string, currency_code = 'AUD'): Amount {
  const value = decimalString(text);
  if (value === null) throw new Error(`not a decimal: ${text}`);
  return { value, currency_code };
}

/** An asset with a balance and no roll-up, for tests and QA pages. */
export function assetNode(name: string, fields: Partial<AccountNode> = {}): AccountNode {
  return {
    id: name.toLowerCase().replaceAll(' ', '-'),
    name,
    account_type: 'Asset',
    mask: null,
    balance: amount('0'),
    rollup: [],
    rollup_archived: [],
    has_sub_accounts: false,
    has_postings: true,
    parent_id: null,
    tags: [],
    opened_on: null,
    closed_on: null,
    ...fields,
  };
}

/** The details of `node` as an open account that holds AUD. */
export function detailOf(node: AccountNode, fields: Partial<AccountDetail> = {}): AccountDetail {
  return {
    id: node.id,
    name: node.name,
    path: node.name,
    parent_id: node.parent_id,
    account_type: node.account_type,
    description: null,
    commodity_codes: ['AUD'],
    tags: node.tags,
    opened_on: null,
    closed_on: null,
    archived: false,
    acquisition: null,
    event_count: 1,
    ...fields,
  };
}

/** An account's AUD figures with the closing balance `closing`. */
export function statsOf(closing: string): AccountStats {
  return {
    inflow: amount('5'),
    outflow: amount('2'),
    internal: amount('0'),
    net: amount('3'),
    opening_balance: amount('0'),
    closing_balance: amount(closing),
    tx_count: 4,
    real_opening: null,
    real_closing: null,
    first_activity: '2026-01-05',
    includes_archived: false,
  };
}
