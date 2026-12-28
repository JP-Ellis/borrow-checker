<script lang="ts">
interface Props {
  profile: string;
  disabled: boolean;
  onchoose: (files: File[]) => void;
}

/** Opens the browser's file chooser for one profile's statements. */
const { profile, disabled, onchoose }: Props = $props();

function choose({ currentTarget: input }: Event & { currentTarget: HTMLInputElement }) {
  const files = [...(input.files ?? [])];
  // Else choosing the same file again would raise no event.
  input.value = '';
  if (files.length > 0) onchoose(files);
}
</script>

<label class={{ disabled }}>
  Upload…
  <input
    class="sr-only"
    type="file"
    multiple
    aria-label={`Upload statements for ${profile}`}
    {disabled}
    onchange={choose}
  >
</label>

<style lang="scss">
@use 'import';
@use 'mixins/focus';

label {
  @include import.button;
  // Holds the hidden input, so that focusing it does not scroll the page.
  position: relative;
  white-space: nowrap;

  &:has(:focus-visible) { @include focus.focus-ring; }
}

.disabled {
  color: var(--bc-ink-dim);
  cursor: not-allowed;
}
</style>
