<script lang="ts">
import CardIndex from '../../CardIndex.svelte';

const CARDS = [
  {
    title: 'General (populated)',
    path: '/__test/page/settings/populated',
    description: 'Settings with an anchor date and plugin paths, in the page frame.',
  },
  {
    title: 'General (minimal)',
    path: '/__test/page/settings/minimal',
    description: 'Settings with no anchor date and no plugin paths.',
  },
  {
    title: 'General (no config path)',
    path: '/__test/page/settings/no-config-path',
    description: 'Settings with no config file path, which the hint words around.',
  },
  {
    title: 'Currencies',
    path: '/__test/page/settings/currencies',
    description: 'The currency registry: loading, failed, clean, edited and refused.',
  },
  {
    title: 'Accounts',
    path: '/__test/page/settings/accounts',
    description: 'The accounts table: saved accounts of every kind, loading, failed and empty.',
  },
  {
    title: 'Accounts (staged)',
    path: '/__test/page/settings/accounts-staged',
    description: 'Account rows that are edited, refused, focused and new.',
  },
  {
    title: 'Backup',
    path: '/__test/page/settings/backup',
    description: 'Backup settings and the pool: loading, failed, clean, edited and empty.',
  },
  {
    title: 'Transfers',
    path: '/__test/page/settings/transfers',
    description: 'Suggested transfers: loading, failed, empty, a running merge and a failed one.',
  },
  {
    title: 'Access',
    path: '/__test/page/settings/access',
    description: 'Computers and machine tokens: loading, failed, empty, expired and confirmations.',
  },
];
</script>

<CardIndex heading="pages / settings" cards={CARDS} />
