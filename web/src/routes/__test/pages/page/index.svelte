<script lang="ts">
import CardIndex from '../../CardIndex.svelte';

const CARDS = [
  {
    title: 'accounts',
    path: '/__test/page/accounts',
    description: 'Full account view and sub-components.',
  },
  {
    title: 'activate',
    path: '/__test/page/activate',
    description: 'Approving a computer: enter a code, then approve or deny.',
  },
  {
    title: 'budget',
    path: '/__test/page/budget',
    description: 'Budget page and sub-components.',
  },
  {
    title: 'import',
    path: '/__test/page/import',
    description: 'Import page: profiles, preview, outcome, history and discard.',
  },
  {
    title: 'plugins',
    path: '/__test/page/plugins',
    description: 'Plugins page: empty state, populated table, and error state.',
  },
  {
    title: 'settings',
    path: '/__test/page/settings',
    description: 'Settings page: configuration, currencies and backup.',
  },
];
</script>

<CardIndex heading="pages" cards={CARDS} />
