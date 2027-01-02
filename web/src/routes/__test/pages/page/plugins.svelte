<script lang="ts">
import CardIndex from '../../CardIndex.svelte';

const CARDS = [
  {
    title: 'Plugins (empty)',
    path: '/__test/page/plugins/empty',
    description: 'Empty state — no plugins installed.',
  },
  {
    title: 'Plugins (full)',
    path: '/__test/page/plugins/full',
    description: 'Populated table — two importers, one of them deprecated, and a report plugin.',
  },
  {
    title: 'Plugins (error)',
    path: '/__test/page/plugins/error',
    description: 'Error state — API command returned an error.',
  },
];
</script>

<CardIndex heading="pages / plugins" cards={CARDS} />
