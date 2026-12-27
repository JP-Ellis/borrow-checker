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
    title: 'BudgetDetail',
    path: '/__test/page/budget/budget-detail',
    description: 'A budget’s revisions and actions, and the transactions behind a row.',
  },
  {
    title: 'RevisionForm',
    path: '/__test/page/budget/revision-form',
    description: 'Adding and amending: an expression, saving, refused and out of date.',
  },
  {
    title: 'NewBudget',
    path: '/__test/page/budget/new-budget',
    description: 'Creating a budget: its account list in every state, and a lost answer.',
  },
  {
    title: 'PeriodEditor',
    path: '/__test/page/budget/period-editor',
    description: 'Each kind of period with fields, valid and not.',
  },
  {
    title: 'TagFilterSelect',
    path: '/__test/page/budget/tag-filter-select',
    description: 'A budget’s tag filter: none, chosen, unknown and disabled.',
  },
];
</script>

<CardIndex heading="pages / budget" cards={CARDS} />
