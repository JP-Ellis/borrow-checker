/** The edits the Currencies section stages, before the server sees them. */
import type { CommodityInfo, CommodityPatch } from '#lib/api/generated/contract.ts';

/** `stored` as it reads once `patch` applies. */
export function patched(stored: CommodityInfo, patch: CommodityPatch): CommodityInfo {
  const { add_aliases = [], remove_aliases = [], ...fields } = patch;
  return {
    ...stored,
    ...fields,
    aliases: [...stored.aliases.filter((alias) => !remove_aliases.includes(alias)), ...add_aliases],
  };
}

/** The part of `patch` that changes `stored`, or `null` when nothing does. */
export function changes(stored: CommodityInfo, patch: CommodityPatch): CommodityPatch | null {
  const { add_aliases = [], remove_aliases = [], ...fields } = patch;
  const removed = remove_aliases.filter((alias) => stored.aliases.includes(alias));
  const changed: CommodityPatch = Object.fromEntries(
    Object.entries(fields).filter(([name, value]) => stored[name as keyof typeof fields] !== value),
  );
  if (add_aliases.length > 0) changed.add_aliases = add_aliases;
  if (removed.length > 0) changed.remove_aliases = removed;
  return Object.keys(changed).length === 0 ? null : changed;
}

/** `patch` with `alias` staged for removal, or no longer staged for addition. */
export function withoutAlias(
  stored: CommodityInfo,
  patch: CommodityPatch,
  alias: string,
): CommodityPatch {
  const { add_aliases = [], remove_aliases = [] } = patch;
  return {
    ...patch,
    add_aliases: add_aliases.filter((added) => added !== alias),
    remove_aliases: stored.aliases.includes(alias) ? [...remove_aliases, alias] : remove_aliases,
  };
}
