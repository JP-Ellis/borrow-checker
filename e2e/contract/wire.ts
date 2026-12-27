import type { DecimalString } from '../../web/src/lib/api/generated/contract.js';

/**
 * `T` as JSON text carries it: a decimal is a plain string, since only
 * `decimalString` or a decoded reply gives one its brand.
 */
export type Wire<T> = T extends DecimalString
  ? string
  : T extends string | number | boolean | null | undefined
    ? T
    : { [K in keyof T]: Wire<T[K]> };
