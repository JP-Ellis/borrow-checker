/**
 * What a page may write against the generated client. `mise run //e2e:lint`
 * type-checks this file and nothing runs it. Each `@ts-expect-error` fails the
 * check once the line below it is allowed.
 */
import {
  type AccountPatchDto,
  ApiError,
  type Commands,
  call,
  decimalString,
} from '../../web/src/lib/api/generated/contract.js';

// MARK: Arguments

await call('list_accounts');
await call('list_accounts', {});
await call('list_rejected_sources');
await call('list_rejected_sources', { account: null });
// @ts-expect-error a command with arguments needs them
await call('get_transaction');
// @ts-expect-error a missing field
await call('delete_transaction', { id: 'transaction_1' });
// @ts-expect-error an unknown field
await call('get_transaction', { id: 'transaction_1', extra: true });
// @ts-expect-error an argument to a command that takes none
await call('list_accounts', { id: 'account_1' });
// @ts-expect-error an unknown command
await call('list_acounts'); // spellchecker:disable-line

// MARK: Patches

const _unchanged: AccountPatchDto = {};
const _cleared: AccountPatchDto = { parent_id: null, description: null, opened_on: null };
// @ts-expect-error a name cannot be cleared
const _nameless: AccountPatchDto = { name: null };

// MARK: Decimals

// @ts-expect-error text is not a decimal until `decimalString` has checked it
const _unchecked: Commands['suggest_transfers']['output'][number]['amount']['value'] = '10.50';
const _checked: Commands['suggest_transfers']['output'][number]['amount']['value'] | null =
  decimalString('10.50');

// MARK: Replies and errors

const { value, warnings } = await call('get_transaction', { id: 'transaction_1' });
const _description: string = value.description;
const _account: string | null | undefined = warnings[0]?.account_id;

const preview = (await call('preview_import', { profile: 'bank' })).value;
if (preview.kind === 'failed') {
  const _message: string = preview.message;
} else {
  const _rows: number = preview.rows.length;
}

try {
  await call('list_tags');
} catch (failure) {
  if (failure instanceof ApiError && failure.error.kind === 'query') {
    const _start: number | undefined = failure.error.detail[0]?.start;
  }
}
