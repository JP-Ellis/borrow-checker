import { afterEach, expect, test, vi } from 'vitest';
import { local, session } from '#lib/storage.ts';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

test.each([
  { name: 'localStorage', store: local },
  { name: 'sessionStorage', store: session },
])('a blocked $name reads as absent and ignores a write', ({ name, store }) => {
  vi.spyOn(console, 'warn').mockImplementation(() => {});
  // A blocked origin throws on reading the global itself.
  const blocked = vi.spyOn(globalThis, name as 'localStorage', 'get').mockImplementation(() => {
    throw new DOMException('denied', 'SecurityError');
  });
  store.set('bc.example', '1');
  expect(store.get('bc.example')).toBeNull();
  expect(blocked).toHaveBeenCalledTimes(2);
});
