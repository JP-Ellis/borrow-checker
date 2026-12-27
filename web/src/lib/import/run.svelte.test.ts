import { afterEach, expect, test, vi } from 'vitest';
import { preview } from '#lib/testing/import.ts';
import { ImportRun } from './run.svelte.ts';

afterEach(() => vi.unstubAllGlobals());

test('an answer for a profile the user has left is dropped', async () => {
  const pending = new Map<string, (response: Response) => void>();
  vi.stubGlobal('fetch', (_: string, { body }: { body: string }) => {
    const { promise, resolve } = Promise.withResolvers<Response>();
    pending.set((JSON.parse(body) as { profile: string }).profile, resolve);
    return promise;
  });
  const answer = (profile: string) =>
    pending.get(profile)?.(
      Response.json({ value: { kind: 'ready', ...preview({ profile }) }, warnings: [] }),
    );
  const run = new ImportRun({ written: () => {}, releaseFailed: () => {} });

  const left = run.preview('everyday');
  const picked = run.preview('card');
  answer('card');
  await picked;
  answer('everyday');
  await left;

  expect(run.active).toBe('card');
  expect(run.state).toMatchObject({ kind: 'previewed', preview: { profile: 'card' } });
});
