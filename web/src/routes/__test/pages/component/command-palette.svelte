<script lang="ts">
import CardIndex from '../../CardIndex.svelte';

const CARDS = [
  {
    title: 'CommandPalette (empty)',
    path: '/__test/component/command-palette/empty',
    description: 'Blank input: the search copy, and the fields and keys on offer.',
  },
  {
    title: 'CommandPalette (highlight)',
    path: '/__test/component/command-palette/highlight',
    description: 'One run of each token kind.',
  },
  {
    title: 'CommandPalette (accounts)',
    path: '/__test/component/command-palette/accounts',
    description: 'Account paths with the typed text marked, and an ambiguous ending.',
  },
  {
    title: 'CommandPalette (problems)',
    path: '/__test/component/command-palette/problems',
    description: 'An unknown key as an error, with an unknown field and a bad value as warnings.',
  },
  {
    title: 'CommandPalette (no catalog)',
    path: '/__test/component/command-palette/no-catalog',
    description: 'The hint shown when the ledger facts did not load.',
  },
];
</script>

<CardIndex heading="components / command palette" cards={CARDS} />
