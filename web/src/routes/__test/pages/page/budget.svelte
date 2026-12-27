<script lang="ts">
import CardIndex from '../../CardIndex.svelte';

const CARDS = [
  {
    title: 'Budget',
    path: '/__test/page/budget/states',
    description: 'The whole page: loading, failed, empty, loaded and reloading.',
  },
  {
    title: 'BudgetHeader',
    path: '/__test/page/budget/header',
    description: 'Period controls, ignored filter terms and the summary line.',
  },
  {
    title: 'BudgetBar',
    path: '/__test/page/budget/sticky-bar',
    description: 'The one-line window and verdicts that stay in view.',
  },
  {
    title: 'BudgetTree',
    path: '/__test/page/budget/budget-tree',
    description: 'Nested rows: leftovers, an overrun, income and native totals.',
  },
  {
    title: 'BudgetRow',
    path: '/__test/page/budget/budget-row',
    description: 'One row in every state: verdicts, tags, warnings, mixed, percentages.',
  },
  {
    title: 'NativePeriodList',
    path: '/__test/page/budget/native-period-list',
    description: 'A budget’s own periods: loading, failed, and each verdict.',
  },
  {
    title: 'TagFilterSelect',
    path: '/__test/page/budget/tag-filter-select',
    description: 'A budget’s tag filter: none, chosen, unknown and disabled.',
  },
];
</script>

<CardIndex heading="pages / budget" cards={CARDS} />
