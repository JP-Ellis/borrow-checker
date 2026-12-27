<script lang="ts">
import { type Component, untrack } from 'svelte';

/** Renders `component` for a test, with the contexts `provide` sets. */
interface Props {
  provide: () => void;
  component: Component<never>;
  with: object;
}

const { provide, component, with: props }: Props = $props();
const Subject = $derived(component as Component<object>);

untrack(() => provide());
</script>

<Subject {...props} />
