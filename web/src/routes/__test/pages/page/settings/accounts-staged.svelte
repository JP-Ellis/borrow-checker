<script lang="ts">
import Accounts from '#lib/settings/accounts/Accounts.svelte';
import { accountAt, draftsOf, loadOf, TAGS } from '#lib/testing/account-table.ts';
import { provideEditing } from '#lib/testing/editing.ts';
import Specimen from '../../../Specimen.svelte';

provideEditing();

const LIST = ['Boat', 'Car', 'Jar', 'Tin'].map((name) => accountAt(name));

const drafts = draftsOf(LIST);
const [boat, car, jar] = LIST;
if (boat && car && jar) {
  drafts.edit(boat, { description: 'Dinghy', tags: [{ id: 't-work', path: 'work' }] });
  drafts.edit(car, { cost: '12,00', policy: 'straight_line', rate: 'a fifth' });
}
drafts.add();
drafts.add('Asset', 'jar');
</script>

<div class="page">
  <Specimen caption="an edit, refused asset details, and two new accounts">
    <Accounts accounts={loadOf(LIST)} {drafts} tags={TAGS} focus="jar" />
  </Specimen>
</div>
