<script lang="ts">
import CardIndex from '../../CardIndex.svelte';

const CARDS = [
  {
    title: 'AccountSidebar',
    path: '/__test/page/accounts/sidebar',
    description: 'Account tree sidebar: expanded tree and collapsed dot-rail.',
  },
];
</script>

<CardIndex heading="pages / accounts" cards={CARDS} />
