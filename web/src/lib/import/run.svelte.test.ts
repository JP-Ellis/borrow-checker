import { afterEach, expect, test, vi } from 'vitest';
import { preview } from '#lib/testing/import.ts';
import { importRun } from '#lib/testing/import-run.ts';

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
  const run = importRun();

  const left = run.preview('everyday');
  const picked = run.preview('card');
  answer('card');
  await picked;
  answer('everyday');
  await left;

  expect(run.active).toBe('card');
  expect(run.state).toMatchObject({ kind: 'previewed', preview: { profile: 'card' } });
});

const statement = (name: string) => new File(['Date,Amount'], name);
const stored = () =>
  Response.json({ value: { file_name: 'a.csv', already_present: false }, warnings: [] });
const taken = () => Response.json({ kind: 'conflict', detail: 'taken' }, { status: 409 });
const previewed = () => Response.json({ value: { kind: 'ready', ...preview() }, warnings: [] });

/** Answers each request by its path, and lists the paths asked for. */
function serve(replies: Record<string, () => Response | Promise<Response>>): string[] {
  const asked: string[] = [];
  vi.stubGlobal('fetch', async (path: string) => {
    asked.push(path);
    return replies[path]?.();
  });
  return asked;
}

test('an upload sends each file in turn, past a refusal, then previews once', async () => {
  const first = Promise.withResolvers<Response>();
  const asked = serve({
    '/uploads/card/a.csv': () => first.promise,
    '/uploads/card/b.csv': stored,
    '/rpc/preview_import': previewed,
  });
  const run = importRun();

  const upload = run.upload('card', [statement('a.csv'), statement('b.csv')]);
  expect(asked).toEqual(['/uploads/card/a.csv']);
  first.resolve(taken());
  await upload;

  expect(asked).toEqual(['/uploads/card/a.csv', '/uploads/card/b.csv', '/rpc/preview_import']);
  expect(run.uploads.map(({ status }) => status.kind)).toEqual(['refused', 'stored']);
  expect(run.state.kind).toBe('previewed');
});

test('an upload that stored nothing returns to the open preview', async () => {
  const asked = serve({ '/uploads/everyday/a.csv': taken, '/rpc/preview_import': previewed });
  const run = importRun();
  await run.preview('everyday');
  const open = run.state;

  await run.upload('everyday', [statement('a.csv')]);

  expect(run.state).toBe(open);
  expect(asked.filter((path) => path === '/rpc/preview_import')).toHaveLength(1);
});

test('nothing else starts during an upload, and a second choice says so', async () => {
  const held = Promise.withResolvers<Response>();
  const asked = serve({
    '/uploads/card/a.csv': () => held.promise,
    '/rpc/preview_import': previewed,
  });
  const uploadNotStarted = vi.fn();
  const run = importRun({ uploadNotStarted });
  const upload = run.upload('card', [statement('a.csv')]);

  await run.preview('everyday');
  await run.upload('everyday', [statement('b.csv')]);

  expect(uploadNotStarted).toHaveBeenCalledOnce();
  expect(run.active).toBe('card');
  expect(asked).toEqual(['/uploads/card/a.csv']);
  held.resolve(stored());
  await upload;
});

test('an upload whose page closed sends every file and reports them elsewhere', async () => {
  const asked = serve({ '/uploads/card/a.csv': stored, '/uploads/card/b.csv': taken });
  const uploadedAfterLeaving = vi.fn();
  const run = importRun({ uploadedAfterLeaving });

  const upload = run.upload('card', [statement('a.csv'), statement('b.csv')]);
  run.leave();
  await upload;

  expect(asked).toEqual(['/uploads/card/a.csv', '/uploads/card/b.csv']);
  expect(uploadedAfterLeaving).toHaveBeenCalledExactlyOnceWith('card', run.uploads);
});
