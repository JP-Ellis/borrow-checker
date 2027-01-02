<script lang="ts">
import type { ComponentProps } from 'svelte';
import { ApiError } from '#lib/api/generated/contract.ts';
import ReportList from '#lib/reports/ReportList.svelte';
import type { Description } from '#lib/reports/requests.svelte.ts';
import { definition, statementInfo } from '#lib/testing/reports.ts';
import Specimen from '../../../Specimen.svelte';

const LONG = 'Wohnungsbaugenossenschaftsmitgliedsbeitrag';
const REFUSED = new ApiError({
  kind: 'validation',
  detail: `definition \`old-card\`: account \`Liabilities:${LONG}\` is not in the ledger`,
});
const LOCKED = new ApiError({ kind: 'internal', detail: 'database is locked' });

const CASES: readonly [caption: string, props: Omit<ComponentProps<typeof ReportList>, 'href'>][] =
  [
    [
      'described, failing, not installed, and not described yet',
      {
        definitions: {
          value: [
            definition('card'),
            definition(LONG),
            definition('old-card'),
            definition('rent', { reporter: 'rent-ledger', installed: false }),
            definition('travel'),
          ],
          error: undefined,
        },
        descriptions: new Map<string, Description>([
          ['card', statementInfo()],
          [LONG, { ...statementInfo(), title: `Split of ${LONG}` }],
          ['old-card', REFUSED],
        ]),
      },
    ],
    ['loading', { definitions: { value: undefined, error: undefined }, descriptions: new Map() }],
    ['not loaded', { definitions: { value: undefined, error: LOCKED }, descriptions: new Map() }],
  ];
</script>

<div class="showcase">
  {#each CASES as [caption, props] (caption)}
    <Specimen {caption}><ReportList {...props} href={(name) => `#${name}`} /></Specimen>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px 0;
}
</style>
