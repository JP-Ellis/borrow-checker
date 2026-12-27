<script lang="ts">
import CardIndex from '../CardIndex.svelte';

const CARDS = [
  {
    title: 'Typography',
    path: '/__test/fundamentals/typography',
    description: 'Type scale, font families, document flow, and mono specimens.',
  },
  {
    title: 'Colour',
    path: '/__test/fundamentals/colour',
    description: 'Ink scale, surfaces, semantic palette, syntax tokens, and contrast matrix.',
  },
  {
    title: 'Geometry',
    path: '/__test/fundamentals/geometry',
    description: 'Space scale, radius, motion timing, and z-index layers.',
  },
];
</script>

<CardIndex heading="fundamentals" cards={CARDS} />
