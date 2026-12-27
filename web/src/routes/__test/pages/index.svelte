<script lang="ts">
import CardIndex from '../CardIndex.svelte';

const CARDS = [
  {
    title: 'components',
    path: '/__test/component',
    description:
      'Shared UI components: sparkline, stat card, num, status pill, tag token, TOML view.',
  },
  {
    title: 'pages',
    path: '/__test/page',
    description: 'Full page QA: accounts dashboard, register, and sidebar.',
  },
  {
    title: 'fundamentals',
    path: '/__test/fundamentals',
    description: 'Design tokens: type scale, colour system, spacing and geometry.',
  },
];
</script>

<CardIndex heading="QA component index" cards={CARDS} />
