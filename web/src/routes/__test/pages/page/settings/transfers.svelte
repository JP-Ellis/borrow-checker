<script lang="ts">
import { ApiError, type TransferSuggestion } from '#lib/api/generated/contract.ts';
import Transfers from '#lib/settings/Transfers.svelte';
import { pairKey, type Review } from '#lib/settings/transfer-review.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import { provideEditing } from '#lib/testing/editing.ts';
import { suggestion } from '#lib/testing/transfers.ts';
import Specimen from '../../../Specimen.svelte';

provideEditing();

const FIRST = suggestion();
const SEVERAL = [
  FIRST,
  suggestion({
    debit: 'debit-2',
    credit: 'credit-2',
    amount: amount('1250.5', 'USD'),
    debit_account: 'Travel',
    credit_account: 'Checking',
    debit_narration: 'INTERNATIONAL TRANSFER 0000123456789 REFERENCE HOLIDAY SAVINGS JULY',
    credit_narration: '',
  }),
];
const FAILURE = new ApiError({ kind: 'internal', detail: 'the database is locked' });
const REFUSED =
  'Nothing was merged: the transfer from Savings to Mortgage has changed. Check it again.';

const review = (pairs?: TransferSuggestion[], fields: Partial<Review> = {}): Review => ({
  pairs,
  merging: null,
  message: null,
  dismiss: () => {},
  merge: async () => {},
  ...fields,
});
</script>

<div class="page">
  <Specimen caption="loading">{@render section(review(undefined))}</Specimen>
  <Specimen caption="failed">{@render section(review(undefined), FAILURE)}</Specimen>
  <Specimen caption="empty">{@render section(review([]))}</Specimen>
  <Specimen caption="several pairs">{@render section(review(SEVERAL))}</Specimen>
  <Specimen caption="a merge that is running">
    {@render section(review(SEVERAL, { merging: pairKey(FIRST) }))}
  </Specimen>
  <Specimen caption="a merge that failed">
    {@render section(review(SEVERAL, { message: REFUSED }))}
  </Specimen>
</div>

{#snippet section(pairs: Review, cause?: ApiError)}
  <Transfers suggestions={{ error: cause }} review={pairs} onrefresh={() => {}} />
{/snippet}
