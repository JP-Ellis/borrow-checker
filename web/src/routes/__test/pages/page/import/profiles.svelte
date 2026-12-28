<script lang="ts">
import { ApiError, type ImportProfiles } from '#lib/api/generated/contract.ts';
import Profiles from '#lib/import/Profiles.svelte';
import { ImportRun } from '#lib/import/run.svelte.ts';
import Specimen from '../../../Specimen.svelte';

const run = new ImportRun({ written: () => {}, releaseFailed: () => {} });

const PROFILES: ImportProfiles['profiles'] = [
  {
    id: 'profile_1',
    name: 'Everyday & Bills',
    importer: 'csv',
    installed: true,
    config_text: '{\n  "account": "123456789",\n  "source_dir": "statements/everyday"\n}',
    created_at: '2026-01-05T09:00:00Z',
  },
  {
    id: 'profile_2',
    name: 'card',
    importer: 'ofx',
    installed: false,
    config_text: '',
    created_at: '2026-01-05T09:00:00Z',
  },
];
const listed = (documents_root_set: boolean, profiles = PROFILES) => ({
  value: { documents_root_set, profiles },
  error: undefined,
});
const failure = new ApiError({ kind: 'internal', detail: 'database is locked' });
</script>

<div class="page">
  <Specimen caption="loading">
    <Profiles profiles={{ value: undefined, error: undefined }} {run} />
  </Specimen>
  <Specimen caption="failed">
    <Profiles profiles={{ value: undefined, error: failure }} {run} />
  </Specimen>
  <Specimen caption="no profiles"><Profiles profiles={listed(true, [])} {run} /></Specimen>
  <Specimen caption="one ready, one without its importer">
    <Profiles profiles={listed(true)} {run} />
  </Specimen>
  <Specimen caption="no documents root"><Profiles profiles={listed(false)} {run} /></Specimen>
</div>

<style lang="scss">
div {
  display: flex;
  flex-direction: column;
  gap: 32px;
}
</style>
