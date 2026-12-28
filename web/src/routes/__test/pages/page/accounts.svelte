<script lang="ts">
import CardIndex from '../../CardIndex.svelte';

const CARDS = [
  {
    title: 'Full account view',
    path: '/__test/page/accounts/full',
    description: 'Sidebar, account bar, dashboard and register together.',
  },
  {
    title: 'AccountBar',
    path: '/__test/page/accounts/sticky-bar',
    description: 'Account path and balance: plain, filtered, stale and without figures.',
  },
  {
    title: 'AccountDashboard (hero)',
    path: '/__test/page/accounts/hero',
    description: 'Per-account dashboard hero: balance, stat tiles, sparkline.',
  },
  {
    title: 'AccountSidebar',
    path: '/__test/page/accounts/sidebar',
    description: 'Account tree sidebar: expanded tree and collapsed dot-rail.',
  },
  {
    title: 'Register',
    path: '/__test/page/accounts/transaction-register',
    description: 'Rows, paging, loading, empty, failed and stale states.',
  },
];
</script>

<CardIndex heading="pages / accounts" cards={CARDS} />
