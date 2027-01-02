<script lang="ts">
import CardIndex from '../../CardIndex.svelte';

const CARDS = [
  {
    title: 'Reports (list)',
    path: '/__test/page/reports/list',
    description: 'Saved reports: described, failing, not installed, loading and not loaded.',
  },
  {
    title: 'Reports (empty list)',
    path: '/__test/page/reports/list-empty',
    description: 'A ledger without reports names the command that creates one.',
  },
  {
    title: 'Report (full)',
    path: '/__test/page/reports/full',
    description: 'A card statement: parameters, warnings, figures, a chart, a table and groups.',
  },
  {
    title: 'Report (loading)',
    path: '/__test/page/reports/loading',
    description: 'The first run, and a re-run over the last report.',
  },
  {
    title: 'Report (failed)',
    path: '/__test/page/reports/failed',
    description: 'A refused parameter, a failed re-run, an unknown report and an unread value.',
  },
];
</script>

<CardIndex heading="pages / reports" cards={CARDS} />
