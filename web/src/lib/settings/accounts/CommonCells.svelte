<script lang="ts">
import DateField from '#lib/components/DateField.svelte';
import TagPicker from '#lib/components/TagPicker.svelte';
import CommodityPicker from './CommodityPicker.svelte';
import type { AccountFields, Money } from './fields.ts';
import type { KnownTags } from './known-tags.ts';

interface Props {
  fields: AccountFields;
  money: Money;
  tags: KnownTags;
  onedit: (fields: Partial<AccountFields>) => void;
}

/** The cells that a saved account and a new one share. */
const { fields, money, tags, onedit }: Props = $props();
</script>

<td>
  <input
    aria-label="description"
    value={fields.description}
    oninput={({ currentTarget }) => onedit({ description: currentTarget.value })}
  >
</td>
<td>
  <TagPicker
    tags={fields.tags}
    known={tags.list}
    onchange={(chosen) => onedit({ tags: chosen })}
    oncreated={tags.add}
    compact
  />
</td>
<td>
  <CommodityPicker
    codes={fields.commodity_codes}
    known={money.currencies.map(({ code }) => code)}
    onchange={(commodity_codes) => onedit({ commodity_codes })}
  />
</td>
<td>
  <DateField
    label="opened"
    value={fields.opened_on}
    onchange={(opened_on) => onedit({ opened_on })}
  />
</td>

<style lang="scss">
@use 'accounts';

td { @include accounts.cell; }

input {
  @include accounts.field;
  width: 20ch;
  color: var(--bc-ink-soft);
}
</style>
