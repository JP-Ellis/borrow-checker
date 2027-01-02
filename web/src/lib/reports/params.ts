/** A report's parameters in its address, `p.<key>=<text>`, and in its form. */
import type {
  AccountRef,
  ReportParam,
  ReportParamKind,
  ReportParamSpec,
  ReportParamValue,
} from '#lib/api/generated/contract.ts';
import { isIsoDate } from '#lib/period.ts';
import { encodeComponent, encodeQuery } from '#lib/url-state.ts';

/** Keeps a parameter's key apart from the keys of the shell. */
export const PARAM_PREFIX = 'p.';

// MARK: Values

/** `value` as the address spells it. */
export function paramText(value: ReportParamValue): string {
  if ('range' in value) return `${value.range.from}..${value.range.until}`;
  return Object.values(value).join('');
}

/**
 * The value of `kind` that `text` spells, or `null` when it spells none.
 *
 * The server judges the rest: a choice that is not on offer, and a range that
 * ends before it starts.
 */
export function readParam(kind: ReportParamKind, text: string): ReportParamValue | null {
  if (typeof kind === 'object') return { choice: text };
  switch (kind) {
    case 'text':
      return { text };
    case 'date':
      return isIsoDate(text) ? { date: text } : null;
    case 'range': {
      const [from = '', until = '', ...rest] = text.split('..');
      const whole = rest.length === 0 && isIsoDate(from) && isIsoDate(until);
      return whole ? { range: { from, until } } : null;
    }
    case 'boolean':
      return text === 'true' || text === 'false' ? { boolean: text === 'true' } : null;
    case 'account':
      return text === '' ? null : { account: text };
    case 'tag':
      return text === '' ? null : { tag: text };
  }
}

/** The value shown in the form: given, else the default, else `null`. */
export function effectiveValue(
  spec: ReportParamSpec,
  values: readonly ReportParam[],
): ReportParamValue | null {
  return values.find(({ key }) => key === spec.key)?.value ?? spec.default;
}

/** The path a parameter names `account` by, such as `Assets:Bank`. */
export function accountPath(account: AccountRef): string {
  return account.name.replaceAll(' :: ', ':');
}

// MARK: Address

/**
 * The values the address gives, parsed by each spec's kind. A key with no spec,
 * or a value that does not parse, is left out. The first spec of a key reads
 * the first value of that key, as the server does with specs.
 */
export function paramsFromQuery(
  specs: readonly ReportParamSpec[],
  query: URLSearchParams,
): ReportParam[] {
  const firsts = specs.filter(({ key }, i) => specs.findIndex((spec) => spec.key === key) === i);
  return firsts.flatMap(({ key, kind }) => {
    const text = query.get(PARAM_PREFIX + key);
    const value = text === null ? null : readParam(kind, text);
    return value === null ? [] : [{ key, value }];
  });
}

/**
 * The keys in the address, without their prefix, that `paramsFromQuery` leaves
 * out or reads only the first value of.
 */
export function unreadParams(specs: readonly ReportParamSpec[], query: URLSearchParams): string[] {
  const read = new Set(paramsFromQuery(specs, query).map(({ key }) => PARAM_PREFIX + key));
  return [...new Set(query.keys())]
    .filter((key) => key.startsWith(PARAM_PREFIX))
    .filter((key) => !read.has(key) || query.getAll(key).length > 1)
    .map((key) => key.slice(PARAM_PREFIX.length));
}

/** The path of the report `name`, which `filter.href` takes. */
export function reportPath(name: string): string {
  return `/reports/${encodeComponent(name)}`;
}

/**
 * The address for a report and the values given, each written even when it
 * equals its default, so that a link keeps its meaning when the default moves.
 * Keys without the prefix are kept, except `tx`, as in `filter.href`.
 */
export function reportHref(
  name: string,
  values: readonly ReportParam[],
  current: URLSearchParams,
): string {
  const parts: string[] = [];
  for (const [key, text] of current) {
    if (key === 'tx' || key.startsWith(PARAM_PREFIX)) continue;
    // The shell replaces an address that spells its query otherwise.
    const encode = key === 'q' ? encodeQuery : encodeComponent;
    parts.push(`${encodeComponent(key)}=${encode(text)}`);
  }
  for (const { key, value } of values) {
    parts.push(`${encodeComponent(PARAM_PREFIX + key)}=${encodeComponent(paramText(value))}`);
  }
  return reportPath(name) + (parts.length === 0 ? '' : `?${parts.join('&')}`);
}
