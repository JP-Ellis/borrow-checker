import { ImportRun } from '#lib/import/run.svelte.ts';

/** A run whose effects do nothing, save those in `effects`. */
export function importRun(
  effects: Partial<ConstructorParameters<typeof ImportRun>[0]> = {},
): ImportRun {
  return new ImportRun({
    written: () => {},
    releaseFailed: () => {},
    uploadNotStarted: () => {},
    uploadedAfterLeaving: () => {},
    ...effects,
  });
}
