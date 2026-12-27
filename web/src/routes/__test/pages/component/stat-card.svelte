<script lang="ts">
import StatCard from '#lib/components/StatCard.svelte';
import StatCards from '#lib/components/StatCards.svelte';
import Specimen from '../../Specimen.svelte';
</script>

<div class="showcase">
  <Specimen caption="all four tones (reflows as container narrows)">
    <StatCards count={4}>
      <StatCard label="net (30d)" value="+$2,200" sub="avg · commbank" tone="good" />
      <StatCard label="over budget" value="−$340" sub="groceries · 47 tx" tone="bad" />
      <StatCard label="uncategorised" value="3" sub="not categorised" tone="warn" />
      <StatCard label="last import" value="2h ago" sub="commbank-au.wasm" />
    </StatCards>
  </Specimen>

  <Specimen caption="five cards — reflows 5 → 3+2 → 2+2+1 → 1 (last row always fills)">
    <StatCards count={5}>
      <StatCard label="inflow" value="$9,100" />
      <StatCard label="outflow" value="$6,900" />
      <StatCard label="pending" value="0" tone="warn" />
      <StatCard label="synced" value="now" />
      <StatCard label="savings" value="+$2,200" tone="good" />
    </StatCards>
  </Specimen>

  <Specimen caption="long text — overflow behaviour (2 cards always 50/50)">
    <StatCards count={2}>
      <StatCard
        label="a very long eyebrow label that might wrap"
        value="+$1,234,567.89"
        sub="an equally long sub-line with lots of detail"
        tone="good"
      />
      <StatCard label="zero" value="$0.00" />
    </StatCards>
  </Specimen>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
}
</style>
