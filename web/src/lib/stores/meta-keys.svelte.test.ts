import { afterEach, expect, onTestFinished, test, vi } from 'vitest';
import type { MetaKeyDefDto } from '#lib/api/generated/contract.ts';
import { metaKey } from '#lib/testing/definitions.ts';
import { metaKeyStore } from './meta-keys.svelte.ts';

afterEach(() => vi.unstubAllGlobals());

test('a key made here is listed until the next load replaces the list', async () => {
  let stored: MetaKeyDefDto[] = [metaKey('payee', 'text')];
  vi.stubGlobal('fetch', async () => Response.json({ value: stored, warnings: [] }));
  let store: ReturnType<typeof metaKeyStore> | undefined;
  onTestFinished(
    $effect.root(() => {
      store = metaKeyStore();
    }),
  );
  const names = () => store?.list.map(({ key }) => key);
  await expect.poll(names).toEqual(['payee']);

  store?.add(metaKey('weight', 'number'));
  expect(names()).toEqual(['payee', 'weight']);

  stored = [...stored, metaKey('trip', 'text')];
  window.dispatchEvent(new Event('focus'));
  await expect.poll(names).toEqual(['payee', 'trip']);
});
