<script lang="ts">
import { ApiError } from '#lib/api/generated/contract.ts';
import Currencies from '#lib/settings/Currencies.svelte';
import { CurrencyDrafts } from '#lib/settings/currency-drafts.svelte.ts';
import { commodity } from '#lib/testing/definitions.ts';
import Specimen from '../../../Specimen.svelte';

const LIST = [
  commodity('USD', '$', { aliases: ['US$'] }),
  commodity('AUD', 'A$', { aliases: ['AU$'] }),
  commodity('EUR', '€'),
  commodity('BTC', '₿', { aliases: ['XBT'], decimals: 8, is_iso: false, symbol_after: true }),
];
const FAILURE = new ApiError({ kind: 'internal', detail: 'database is locked' });

const drafts = () => new CurrencyDrafts(() => LIST, { written: () => {}, failed: () => {} });

const clean = drafts();

const edited = drafts();
const [usd, aud, eur] = edited.rows;
if (usd && aud && eur) {
  edited.edit(usd, { symbol: 'U$', decimals: 3 });
  edited.addAlias(aud, 'AUD$');
  edited.remove(eur);
}
edited.add();

const conflicting = drafts();
const second = conflicting.rows[1];
if (second) conflicting.addAlias(second, '$');
</script>

<div class="page">
  <Specimen caption="loading">
    <Currencies currencies={{ value: undefined, error: undefined }} drafts={clean} />
  </Specimen>
  <Specimen caption="failed">
    <Currencies currencies={{ value: undefined, error: FAILURE }} drafts={clean} />
  </Specimen>
  <Specimen caption="clean">
    <Currencies currencies={{ value: LIST, error: undefined }} drafts={clean} />
  </Specimen>
  <Specimen caption="an edit, a deletion and a new row">
    <Currencies currencies={{ value: LIST, error: undefined }} drafts={edited} />
  </Specimen>
  <Specimen caption="a marker two currencies claim, after a reload that failed">
    <Currencies currencies={{ value: LIST, error: FAILURE }} drafts={conflicting} />
  </Specimen>
</div>
