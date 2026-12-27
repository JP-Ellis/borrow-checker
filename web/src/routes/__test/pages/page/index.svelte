<script lang="ts">
import CardIndex from '../../CardIndex.svelte';

const CARDS = [
  {
    title: 'accounts',
    path: '/__test/page/accounts',
    description: 'Full account view and sub-components.',
  },
  {
    title: 'plugins',
    path: '/__test/page/plugins',
    description: 'Plugins page: empty state, populated table, and error state.',
  },
];
</script>

<CardIndex heading="pages" cards={CARDS} />
