<script lang="ts">
import CardIndex from '../../CardIndex.svelte';

const CARDS = [
  {
    title: 'Import profiles',
    path: '/__test/page/import/profiles',
    description: 'Loading, failed, empty, blocked and ready profiles.',
  },
  {
    title: 'Import preview',
    path: '/__test/page/import/preview',
    description: 'A preview with every blocker, fate, leg note and total.',
  },
  {
    title: 'Import run',
    path: '/__test/page/import/run',
    description: 'Every other state of a run: in flight, changed, done and failed.',
  },
  {
    title: 'Import upload',
    path: '/__test/page/import/upload',
    description: 'The Upload control, and an upload under way, stored, refused and unanswered.',
  },
  {
    title: 'Import history',
    path: '/__test/page/import/history',
    description: 'Loading, failed, empty and listed batches, one with its details open.',
  },
  {
    title: 'Import discard',
    path: '/__test/page/import/discard',
    description: 'A discard that is loading, ready, in flight, blocked and failed.',
  },
];
</script>

<CardIndex heading="pages / import" cards={CARDS} />
