<script lang="ts">
import type { ReportSection as Section } from '#lib/api/generated/contract.ts';
import ReportNote from '#lib/reports/ReportNote.svelte';
import ReportSection from '#lib/reports/ReportSection.svelte';
import Specimen from '../../Specimen.svelte';

const SECTIONS: readonly (Pick<Section, 'title' | 'collapsed'> & { caption: string })[] = [
  { caption: 'no title — it cannot fold', title: null, collapsed: false },
  { caption: 'starts unfolded', title: 'Purchases', collapsed: false },
  { caption: 'starts folded', title: 'Payment', collapsed: true },
  {
    caption: 'a long title',
    title: 'Purchases that the bank processed after the statement closed in December',
    collapsed: false,
  },
  {
    caption: 'a long word',
    title: 'Wohnungsbaugenossenschaftsmitgliedsbeitrag',
    collapsed: false,
  },
];
</script>

<div class="showcase">
  {#each SECTIONS as { caption, title, collapsed } (caption)}
    <Specimen {caption}>
      <ReportSection section={{ title, collapsed, blocks: [] }}>
        <ReportNote note={{ text: 'The first block.', tone: 'neutral' }} />
        <ReportNote note={{ text: 'The second block.', tone: 'warn' }} />
      </ReportSection>
    </Specimen>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
}
</style>
