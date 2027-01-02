/** Stands in for `$app/state` and `$app/navigation`, in tests of a page that reads its address. */

class Address {
  url = $state.raw(new URL('http://test/'));
}

export const page = new Address();

/** Keeps every navigation from ending until it resolves. */
export const navigation: { hold: Promise<void> | undefined } = { hold: undefined };

let latest = 0;

/** Shows `href`, unless another navigation starts before this one ends. */
export async function goto(href: string): Promise<void> {
  latest += 1;
  const own = latest;
  await navigation.hold;
  if (own === latest) page.url = new URL(href, page.url);
}
