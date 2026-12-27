<script lang="ts">
import StatusPill from '#lib/components/StatusPill.svelte';
import Specimen from '../../Specimen.svelte';
</script>

<div class="showcase">
  <Specimen caption="typical labels — one per tone">
    <div class="column">
      <StatusPill label="synced" tone="good" />
      <StatusPill label="pending" tone="warn" />
      <StatusPill label="error" tone="bad" />
      <StatusPill label="discarded" tone="muted" />
    </div>
  </Specimen>

  <Specimen caption="inline row — all tones side by side">
    <div class="row">
      <StatusPill label="good" tone="good" />
      <StatusPill label="warn" tone="warn" />
      <StatusPill label="bad" tone="bad" />
      <StatusPill label="discarded" tone="muted" />
    </div>
  </Specimen>

  <Specimen caption="long label — overflow">
    <StatusPill label="a very long status label" tone="warn" />
  </Specimen>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 24px;
  padding: 24px;
}

.column {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.row {
  display: flex;
  gap: 8px;
}
</style>
