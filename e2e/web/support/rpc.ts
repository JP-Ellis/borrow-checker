/** The body `bc-server` answers a successful command with. */
export interface Reply<T> {
  value: T;
  warnings: object[];
}

/** A success body for `page.route` to fulfil: `value` in the envelope, without warnings. */
export function reply<T>(value: T): Reply<T> {
  return { value, warnings: [] };
}
